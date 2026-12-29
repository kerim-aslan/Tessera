#![cfg_attr(windows, windows_subsystem = "windows")]

//! Interactive Tessera Component Showcase & Test Executable.
//!
//! Run with:
//!   cargo run --release -p tessera --example component_showcase

use std::collections::HashMap;

use tessera::core::FileDropEvent;
use tessera::prelude::*;
use tessera::ui::{DragPayload, GraphEdge, GraphNode};

const SHOWCASE_TESS: &str = include_str!("component_showcase.tess");

fn map_item(pairs: &[(&str, UiValue)]) -> HashMap<String, UiValue> {
    let mut m = HashMap::with_capacity(pairs.len());
    for (k, v) in pairs {
        m.insert((*k).to_string(), v.clone());
    }
    m
}

fn s_val(s: impl Into<String>) -> UiValue {
    UiValue::String(s.into())
}

fn b_val(b: bool) -> UiValue {
    UiValue::Bool(b)
}

fn n_val(n: f64) -> UiValue {
    UiValue::Number(n)
}

fn c_val(c: Color) -> UiValue {
    UiValue::Color(c)
}

fn color_hex(c: Color) -> String {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn build_virtual_grid_items(count: usize) -> Vec<HashMap<String, UiValue>> {
    let palette = [
        Color::hex(0x6D7AF2),
        Color::hex(0x3B8A76),
        Color::hex(0xC76D4A),
        Color::hex(0xBA5D7D),
        Color::hex(0x5B92C9),
        Color::hex(0x8C78B8),
    ];
    let icons = ["image", "layers", "file", "code", "sparkle", "grid"];
    (0..count)
        .map(|i| {
            let tint = palette[i % palette.len()].with_alpha(0.22);
            map_item(&[
                ("id", s_val(format!("item_{i}"))),
                ("label", s_val(format!("Asset #{i:04}"))),
                ("color", c_val(tint)),
                ("icon", s_val(icons[i % icons.len()])),
            ])
        })
        .collect()
}

fn seed_node_graph(ui: &mut TessRuntime) {
    let Some(id) = ui.tree.by_id("node_graph") else {
        return;
    };
    let Some(node) = ui.tree.get_mut(id) else {
        return;
    };
    let WidgetKind::NodeGraph(ref mut st) = node.widget else {
        return;
    };
    st.nodes = vec![
        GraphNode {
            id: "src".into(),
            title: "Texture Source".into(),
            x: 24.0,
            y: 34.0,
            w: 138.0,
            h: 76.0,
            inputs: vec![],
            outputs: vec!["RGBA".into()],
            selected: false,
        },
        GraphNode {
            id: "flt".into(),
            title: "OKLCH Pastel".into(),
            x: 204.0,
            y: 20.0,
            w: 138.0,
            h: 82.0,
            inputs: vec!["In".into()],
            outputs: vec!["Color".into()],
            selected: false,
        },
        GraphNode {
            id: "bld".into(),
            title: "Soft Blend".into(),
            x: 204.0,
            y: 128.0,
            w: 138.0,
            h: 82.0,
            inputs: vec!["Base".into(), "Mask".into()],
            outputs: vec!["Out".into()],
            selected: false,
        },
        GraphNode {
            id: "out".into(),
            title: "GPU Output".into(),
            x: 386.0,
            y: 66.0,
            w: 132.0,
            h: 76.0,
            inputs: vec!["Final".into()],
            outputs: vec![],
            selected: false,
        },
    ];
    st.edges = vec![
        GraphEdge {
            from_node: "src".into(),
            from_pin: 0,
            to_node: "flt".into(),
            to_pin: 0,
        },
        GraphEdge {
            from_node: "src".into(),
            from_pin: 0,
            to_node: "bld".into(),
            to_pin: 0,
        },
        GraphEdge {
            from_node: "flt".into(),
            from_pin: 0,
            to_node: "out".into(),
            to_pin: 0,
        },
    ];
    st.pan_x = 0.0;
    st.pan_y = 0.0;
    st.zoom = 1.0;
}

fn seed_unit_expression(ui: &mut TessRuntime) {
    let Some(id) = ui.tree.by_id("unit_expr") else {
        return;
    };
    let Some(node) = ui.tree.get_mut(id) else {
        return;
    };
    if let WidgetKind::UnitInput(ref mut st) = node.widget {
        st.editing_text = Some("100 + 50 * 2".into());
    }
}

struct ComponentShowcaseApp {
    ui: TessRuntime,
    bindings: Bindings,
    bindings_dirty: bool,

    // Window & shell state
    sys_appearance: SystemAppearance,
    is_dark: bool,
    density_id: usize,
    is_maximized: bool,
    close_requested: bool,
    pending_radial_origin: Option<Point>,
    last_cursor: Point,
    win_size: Size,
    elapsed: f32,
    fps_smooth: f32,
    last_fps_push: f32,

    // Navigation
    active_tab: String,
    nav_collapsed: bool,

    // Toast
    toast_open: bool,
    toast_msg: String,
    toast_timer: f32,
    toast_duration: f32,

    // Tab 1 — Batch A (Form & Input)
    range_min: f32,
    range_max: f32,
    date_val: String,
    date_open: bool,
    time_val: String,
    time_open: bool,
    multi_options: Vec<HashMap<String, UiValue>>,
    multi_selected: Vec<String>,
    multi_open: bool,
    wheel_color: Color,
    unit_val: f32,
    unit_expr_needs_seed: bool,
    hotkey_val: String,
    search_query: String,
    search_filters: Vec<String>,
    search_active_filters: Vec<String>,

    // Tab 2 — Batch B (Panels, Overlays & Menus)
    tooltip_open: bool,
    alert_open: bool,
    alert_status: String,
    notifications: Vec<HashMap<String, UiValue>>,
    notif_seq: usize,
    split_dd_open: bool,
    drawer_panel_collapsed: bool,
    float_open: bool,
    float_minimized: bool,
    float_x: f32,
    float_y: f32,
    float_w: f32,
    float_h: f32,
    radial_open: bool,
    radial_status: String,
    drop_status: String,
    path_val: String,
    page_num: usize,
    wizard_step: usize,

    // Tab 3 — Batch C (Virtualized Data, Canvas & History)
    grid_items: Vec<HashMap<String, UiValue>>,
    grid_status: String,
    curve_status: String,
    spark_data: Vec<UiValue>,
    node_graph_needs_seed: bool,
    ng_status: String,
    history_items: Vec<HashMap<String, UiValue>>,
    history_idx: usize,
    history_seq: usize,

    // Tab 4 — Phase 1 Infrastructure Playground
    dock_tabs: Vec<HashMap<String, UiValue>>,
    dock_status: String,
    p1_input: String,
    p1_textarea: String,
    p1_code: String,
    p1_toggle: bool,
    p1_check: bool,
    focus_dialog_open: bool,
    modal_input: String,

    // Event log console
    event_logs: Vec<HashMap<String, UiValue>>,
    last_event: String,
}

impl ComponentShowcaseApp {
    fn new() -> Self {
        let ui = TessRuntime::from_source(SHOWCASE_TESS)
            .expect("Failed to parse component_showcase.tess");
        let sys_appearance = query_system_appearance();
        let is_dark = sys_appearance.is_dark;
        let mut bindings = Bindings::new();
        let theme = Theme::from_system_color(sys_appearance.accent, is_dark, true);
        bindings.apply_theme(theme);

        let multi_options = vec![
            map_item(&[("label", s_val("Rust")), ("value", s_val("rust"))]),
            map_item(&[("label", s_val("WGPU")), ("value", s_val("wgpu"))]),
            map_item(&[("label", s_val("AccessKit")), ("value", s_val("accesskit"))]),
            map_item(&[("label", s_val("Pastel UI")), ("value", s_val("pastel"))]),
            map_item(&[("label", s_val("Docking")), ("value", s_val("docking"))]),
            map_item(&[("label", s_val("Virtual")), ("value", s_val("virtual"))]),
        ];

        let history_items = vec![
            map_item(&[("label", s_val("Initial Scene")), ("time", s_val("00:00")), ("icon", s_val("file"))]),
            map_item(&[("label", s_val("Add Pastel Theme")), ("time", s_val("00:12")), ("icon", s_val("palette"))]),
            map_item(&[("label", s_val("Connect Node Graph")), ("time", s_val("00:28")), ("icon", s_val("layers"))]),
            map_item(&[("label", s_val("Tune Spring Curve")), ("time", s_val("00:45")), ("icon", s_val("sparkle"))]),
        ];

        let dock_tabs = vec![
            map_item(&[("id", s_val("scene")), ("title", s_val("Scene")), ("closable", b_val(true))]),
            map_item(&[("id", s_val("props")), ("title", s_val("Inspector")), ("closable", b_val(true))]),
            map_item(&[("id", s_val("assets")), ("title", s_val("Assets")), ("closable", b_val(true))]),
            map_item(&[("id", s_val("console")), ("title", s_val("Output")), ("closable", b_val(true))]),
        ];

        let spark_data = [18.0, 32.0, 27.0, 48.0, 42.0, 66.0, 58.0, 74.0, 62.0, 88.0, 71.0, 92.0]
            .into_iter()
            .map(n_val)
            .collect();

        let grid_items = build_virtual_grid_items(1024);

        let mut app = Self {
            ui,
            bindings,
            bindings_dirty: true,
            sys_appearance,
            is_dark,
            density_id: 1,
            is_maximized: false,
            close_requested: false,
            pending_radial_origin: None,
            last_cursor: Point::new(640.0, 390.0),
            win_size: Size::new(1280.0, 820.0),
            elapsed: 0.0,
            fps_smooth: 60.0,
            last_fps_push: 0.0,
            active_tab: "form".into(),
            nav_collapsed: false,
            toast_open: false,
            toast_msg: String::new(),
            toast_timer: 0.0,
            toast_duration: 3.4,
            range_min: 20.0,
            range_max: 75.0,
            date_val: "2026-12-28".into(),
            date_open: false,
            time_val: "14:30".into(),
            time_open: false,
            multi_options,
            multi_selected: vec!["rust".into(), "wgpu".into()],
            multi_open: false,
            wheel_color: Color::hex(0x6D7AF2),
            unit_val: 200.0,
            unit_expr_needs_seed: true,
            hotkey_val: "Ctrl+Shift+S".into(),
            search_query: String::new(),
            search_filters: vec!["Batch A".into(), "Batch B".into(), "Batch C".into(), "Phase 1".into()],
            search_active_filters: vec!["Batch A".into()],
            tooltip_open: false,
            alert_open: false,
            alert_status: "idle".into(),
            notifications: Vec::new(),
            notif_seq: 0,
            split_dd_open: false,
            drawer_panel_collapsed: false,
            float_open: false,
            float_minimized: false,
            float_x: 420.0,
            float_y: 160.0,
            float_w: 280.0,
            float_h: 170.0,
            radial_open: false,
            radial_status: "none".into(),
            drop_status: "Waiting for drag payload or OS file drop...".into(),
            path_val: "C:/Tessera/crates/tessera-ui/src".into(),
            page_num: 1,
            wizard_step: 1,
            grid_items,
            grid_status: "1024 items · none selected".into(),
            curve_status: "2 pts".into(),
            spark_data,
            node_graph_needs_seed: true,
            ng_status: "4 nodes · 3 edges".into(),
            history_items,
            history_idx: 3,
            history_seq: 4,
            dock_tabs,
            dock_status: "4 tabs".into(),
            p1_input: "Try Turkish IME (ğüşıöç), Ctrl+C/V/X, Ctrl+Z/Y".into(),
            p1_textarea: "Line 1: Select across lines with mouse drag.\nLine 2: Press Ctrl+Z / Ctrl+Y for undo & redo.".into(),
            p1_code: "button(\"Save\") {\n    variant: \"filled\"\n    on_click: app.save()\n}".into(),
            p1_toggle: true,
            p1_check: false,
            focus_dialog_open: false,
            modal_input: String::new(),
            event_logs: Vec::new(),
            last_event: "Ready — interact with any widget".into(),
        };
        app.push_log("info", "app", "Component Showcase initialized (Phase 1 + 24 Phase 2 widgets)");
        app.sync_bindings();
        app
    }

    fn push_log(&mut self, level: &str, source: &str, message: impl Into<String>) {
        let msg = message.into();
        let mins = (self.elapsed / 60.0).floor() as u32;
        let secs = (self.elapsed % 60.0).floor() as u32;
        let stamp = format!("{mins:02}:{secs:02}");
        self.last_event = msg.clone();
        self.event_logs.push(map_item(&[
            ("level", s_val(level)),
            ("time", s_val(stamp)),
            ("source", s_val(source)),
            ("message", s_val(msg)),
        ]));
        if self.event_logs.len() > 80 {
            self.event_logs.drain(0..(self.event_logs.len() - 80));
        }
        self.bindings_dirty = true;
    }

    fn push_notification(&mut self, tone: &str, message: &str) {
        self.notif_seq += 1;
        let id = format!("n_{}", self.notif_seq);
        self.notifications.push(map_item(&[
            ("id", s_val(&id)),
            ("message", s_val(message)),
            ("tone", s_val(tone)),
            ("action_label", s_val("View")),
            ("ttl", n_val(5.0)),
        ]));
        if self.notifications.len() > 8 {
            self.notifications.drain(0..(self.notifications.len() - 8));
        }
        self.push_log(tone, "notify", format!("Pushed {tone} notification ({id}): {message}"));
    }

    fn apply_theme(&mut self, window: Option<&WindowController>) {
        let mut theme = Theme::from_system_color(self.sys_appearance.accent, self.is_dark, true);
        theme.density = match self.density_id {
            0 => Density::Compact,
            2 => Density::Spacious,
            _ => Density::Regular,
        };
        self.bindings.apply_theme(theme);
        if let Some(w) = window {
            w.set_dark_mode(self.is_dark);
        }
        self.bindings_dirty = true;
    }

    fn sync_bindings(&mut self) {
        // Window & header
        self.bindings.set_num("app.win_border_w", if self.is_maximized { 0.0 } else { 1.0 });
        self.bindings.set_num("app.win_radius", if self.is_maximized { 0.0 } else { 12.0 });
        self.bindings.set_num("app.density_id", self.density_id as f64);
        self.bindings.set_str("app.mode_label", if self.is_dark { "Light" } else { "Dark" });
        self.bindings.set_str("app.fps_label", format!("{:.0} FPS · GPU", self.fps_smooth));

        // NavRail
        let nav_items = vec![
            map_item(&[("id", s_val("form")), ("label", s_val("Form & Input")), ("icon", s_val("sliders")), ("badge", s_val("A"))]),
            map_item(&[("id", s_val("panels")), ("label", s_val("Panels & Overlays")), ("icon", s_val("layers")), ("badge", s_val("B"))]),
            map_item(&[("id", s_val("data")), ("label", s_val("Data & Canvas")), ("icon", s_val("grid")), ("badge", s_val("C"))]),
            map_item(&[("id", s_val("infra")), ("label", s_val("Phase 1 Infra")), ("icon", s_val("terminal")), ("badge", s_val("P1"))]),
        ];
        self.bindings.set_list("app.nav_items", nav_items);
        self.bindings.set_str("app.active_tab", &self.active_tab);
        self.bindings.set_bool("app.nav_collapsed", self.nav_collapsed);
        self.bindings.set_bool("app.tab_form", self.active_tab == "form");
        self.bindings.set_bool("app.tab_panels", self.active_tab == "panels");
        self.bindings.set_bool("app.tab_data", self.active_tab == "data");
        self.bindings.set_bool("app.tab_infra", self.active_tab == "infra");

        // Toast
        self.bindings.set_bool("app.toast_open", self.toast_open);
        self.bindings.set_str("app.toast_msg", &self.toast_msg);
        let prog = (self.toast_timer / self.toast_duration.max(0.1)).clamp(0.0, 1.0);
        self.bindings.set_num("app.toast_progress", prog as f64);

        // Tab 1 — Batch A
        self.bindings.set_num("app.range_min", self.range_min as f64);
        self.bindings.set_num("app.range_max", self.range_max as f64);
        let rtxt = format!("{:.0} – {:.0}", self.range_min, self.range_max);
        self.bindings.set_str("app.range_text", &rtxt);
        self.bindings.set_str("app.range_readout", &rtxt);
        self.bindings.set_str("app.date_val", &self.date_val);
        self.bindings.set_bool("app.date_open", self.date_open);
        self.bindings.set_str("app.time_val", &self.time_val);
        self.bindings.set_bool("app.time_open", self.time_open);
        self.bindings.set_list("app.multi_options", self.multi_options.clone());
        self.bindings.set(
            "app.multi_selected",
            UiValue::Tuple(self.multi_selected.iter().map(s_val).collect()),
        );
        self.bindings.set_bool("app.multi_open", self.multi_open);
        self.bindings.set_str("app.multi_readout", format!("{} selected", self.multi_selected.len()));
        self.bindings.set_color("app.wheel_color", self.wheel_color);
        self.bindings.set_str("app.wheel_hex", color_hex(self.wheel_color));
        self.bindings.set_num("app.unit_val", self.unit_val as f64);
        self.bindings.set_str("app.unit_readout", format!("{:.1} px", self.unit_val));
        self.bindings.set_str("app.hotkey_val", &self.hotkey_val);
        self.bindings.set_str(
            "app.hotkey_readout",
            if self.hotkey_val.is_empty() { "unbound" } else { self.hotkey_val.as_str() },
        );
        self.bindings.set_str("app.search_query", &self.search_query);
        self.bindings.set(
            "app.search_filters",
            UiValue::Tuple(self.search_filters.iter().map(s_val).collect()),
        );
        self.bindings.set(
            "app.search_active_filters",
            UiValue::Tuple(self.search_active_filters.iter().map(s_val).collect()),
        );
        let q_len = self.search_query.trim().len();
        let matches = 24usize.saturating_sub(q_len * 2)
            .min(6 + self.search_active_filters.len() * 5);
        self.bindings.set_str("app.search_count", format!("{matches} matches"));

        // Tab 2 — Batch B
        self.bindings.set_bool("app.tooltip_open", self.tooltip_open);
        self.bindings.set_bool("app.alert_open", self.alert_open);
        self.bindings.set_str("app.alert_status", &self.alert_status);
        self.bindings.set_list("app.notifications", self.notifications.clone());
        self.bindings.set_bool("app.split_dd_open", self.split_dd_open);
        self.bindings.set_list(
            "app.split_dd_items",
            vec![
                map_item(&[("label", s_val("Deploy Staging")), ("value", s_val("staging")), ("icon", s_val("upload"))]),
                map_item(&[("label", s_val("Run Tests")), ("value", s_val("tests")), ("icon", s_val("check"))]),
                map_item(&[("separator", b_val(true))]),
                map_item(&[("label", s_val("Rollback")), ("value", s_val("rollback")), ("danger", b_val(true)), ("icon", s_val("trash"))]),
            ],
        );
        self.bindings.set_bool("app.drawer_panel_collapsed", self.drawer_panel_collapsed);
        self.bindings.set_str(
            "app.drawer_btn_label",
            if self.drawer_panel_collapsed { "Expand Panel" } else { "Collapse Panel" },
        );
        self.bindings.set_bool("app.float_open", self.float_open);
        self.bindings.set_bool("app.float_minimized", self.float_minimized);
        self.bindings.set_num("app.float_x", self.float_x as f64);
        self.bindings.set_num("app.float_y", self.float_y as f64);
        self.bindings.set_str(
            "app.floating_btn_label",
            if self.float_open { "Hide Floating Panel" } else { "Show Floating Panel" },
        );
        self.bindings.set_str(
            "app.floating_status",
            format!("{:.0},{:.0} ({:.0}×{:.0})", self.float_x, self.float_y, self.float_w, self.float_h),
        );
        self.bindings.set_bool("app.radial_open", self.radial_open);
        self.bindings.set_str("app.radial_status", &self.radial_status);
        self.bindings.set_list(
            "app.radial_items",
            vec![
                map_item(&[("label", s_val("Copy")), ("value", s_val("copy")), ("icon", s_val("copy"))]),
                map_item(&[("label", s_val("Paste")), ("value", s_val("paste")), ("icon", s_val("clipboard"))]),
                map_item(&[("label", s_val("Search")), ("value", s_val("search")), ("icon", s_val("search"))]),
                map_item(&[("label", s_val("Save")), ("value", s_val("save")), ("icon", s_val("save"))]),
                map_item(&[("label", s_val("Delete")), ("value", s_val("delete")), ("danger", b_val(true)), ("icon", s_val("trash"))]),
            ],
        );
        self.bindings.set_str("app.drop_status", &self.drop_status);
        self.bindings.set_str("app.path_val", &self.path_val);
        self.bindings.set_num("app.page_num", self.page_num as f64);
        self.bindings.set_str("app.page_readout", format!("Page {} / 12", self.page_num));
        self.bindings.set_num("app.wizard_step", self.wizard_step as f64);
        self.bindings.set(
            "app.wizard_steps_list",
            UiValue::Tuple(vec![
                s_val("Source"),
                s_val("Configure"),
                s_val("Build"),
                s_val("Deploy"),
            ]),
        );

        // Tab 3 — Batch C
        self.bindings.set_list("app.grid_items", self.grid_items.clone());
        self.bindings.set_str("app.grid_status", &self.grid_status);
        self.bindings.set_str("app.curve_status", &self.curve_status);
        self.bindings.set("app.spark_data", UiValue::Tuple(self.spark_data.clone()));
        self.bindings.set_str("app.ng_status", &self.ng_status);
        self.bindings.set_list("app.history_items", self.history_items.clone());
        self.bindings.set_num("app.history_idx", self.history_idx as f64);
        self.bindings.set_str(
            "app.history_status",
            format!("step {} / {}", self.history_idx + 1, self.history_items.len()),
        );

        // Tab 4 — Phase 1 Infra
        self.bindings.set_list("app.dock_tabs", self.dock_tabs.clone());
        self.bindings.set_str("app.dock_status", &self.dock_status);
        self.bindings.set_str("app.p1_input", &self.p1_input);
        self.bindings.set_str("app.p1_textarea", &self.p1_textarea);
        self.bindings.set_str("app.p1_code", &self.p1_code);
        self.bindings.set_bool("app.p1_toggle", self.p1_toggle);
        self.bindings.set_bool("app.p1_check", self.p1_check);
        self.bindings.set_bool("app.focus_dialog_open", self.focus_dialog_open);
        self.bindings.set_str("app.modal_input", &self.modal_input);

        // Event log
        self.bindings.set_list("app.event_logs", self.event_logs.clone());
        self.bindings.set_str("app.last_event", &self.last_event);
    }

    fn handle_action(&mut self, action: ActionEvent, window: &WindowController) {
        match action.name.as_str() {
            // Window & header
            "app.win_minimize" => window.minimize(),
            "app.win_maximize" => window.toggle_maximize(),
            "app.win_close" => self.close_requested = true,
            "app.toggle_theme" => {
                self.is_dark = !self.is_dark;
                self.pending_radial_origin = Some(self.last_cursor);
                self.apply_theme(Some(window));
                self.push_log("info", "theme", format!("Switched to {} mode", if self.is_dark { "Dark" } else { "Light" }));
            }
            "app.set_density" => {
                let id = action.arg_f32(0).unwrap_or(1.0).round() as usize;
                self.density_id = id.min(2);
                self.apply_theme(Some(window));
                let name = match self.density_id {
                    0 => "Compact",
                    2 => "Spacious",
                    _ => "Regular",
                };
                self.push_log("info", "theme", format!("Density set to {name}"));
            }
            "app.trigger_toast" => {
                self.toast_msg = format!("Toast fired at {:.1}s", self.elapsed);
                self.toast_open = true;
                self.toast_timer = self.toast_duration;
                self.push_log("ok", "toast", "Toast notification displayed");
            }
            "app.toast_dismiss" => {
                self.toast_open = false;
                self.bindings_dirty = true;
            }
            "app.select_tab" => {
                if let Some(tab) = action.arg_str(0) {
                    self.active_tab = tab.to_string();
                    if tab == "form" {
                        self.unit_expr_needs_seed = true;
                    } else if tab == "data" {
                        self.node_graph_needs_seed = true;
                    }
                    self.push_log("info", "nav", format!("Switched tab -> {tab}"));
                }
            }
            "app.toggle_nav" => {
                self.nav_collapsed = action.arg_bool(0).unwrap_or(!self.nav_collapsed);
                self.bindings_dirty = true;
            }

            // Tab 1 — Batch A
            "app.range_changed" => {
                if let Some(UiValue::Tuple(t)) = action.args.first() {
                    if let (Some(a), Some(b)) = (t.first().and_then(UiValue::as_f32), t.get(1).and_then(UiValue::as_f32)) {
                        self.range_min = a;
                        self.range_max = b;
                        self.push_log("info", "range_slider", format!("Range -> {a:.0}..{b:.0}"));
                    }
                }
            }
            "app.date_toggle" => {
                self.date_open = !self.date_open;
                self.bindings_dirty = true;
            }
            "app.date_changed" => {
                if let Some(v) = action.arg_str(0) {
                    self.date_val = v.to_string();
                    self.date_open = false;
                    self.push_log("info", "date_picker", format!("Date -> {v}"));
                }
            }
            "app.date_close" => {
                self.date_open = false;
                self.bindings_dirty = true;
            }
            "app.time_toggle" => {
                self.time_open = !self.time_open;
                self.bindings_dirty = true;
            }
            "app.time_changed" => {
                if let Some(v) = action.arg_str(0) {
                    self.time_val = v.to_string();
                    self.time_open = false;
                    self.push_log("info", "time_picker", format!("Time -> {v}"));
                }
            }
            "app.time_close" => {
                self.time_open = false;
                self.bindings_dirty = true;
            }
            "app.multi_toggle" => {
                self.multi_open = !self.multi_open;
                self.bindings_dirty = true;
            }
            "app.multi_changed" => {
                if let Some(val) = action.args.first() {
                    match val {
                        UiValue::Tuple(items) => {
                            self.multi_selected = items.iter().map(UiValue::to_display_string).collect();
                        }
                        UiValue::List(list) => {
                            self.multi_selected = list
                                .iter()
                                .filter_map(|m| m.get("value").or_else(|| m.get("label")).map(UiValue::to_display_string))
                                .collect();
                        }
                        _ => {}
                    }
                    self.push_log("info", "multi_select", format!("Tags -> {:?}", self.multi_selected));
                }
            }
            "app.multi_close" => {
                self.multi_open = false;
                self.bindings_dirty = true;
            }
            "app.wheel_changed" => {
                if let Some(c) = action.args.first().and_then(UiValue::as_color) {
                    self.wheel_color = c;
                    self.push_log("info", "color_wheel", format!("Color -> {}", color_hex(c)));
                }
            }
            "app.unit_changed" => {
                if let Some(v) = action.arg_f32(0) {
                    self.unit_val = v;
                    self.push_log("ok", "unit_input", format!("Evaluated -> {v:.2} px"));
                }
            }
            "app.reset_unit_expr" => {
                self.unit_expr_needs_seed = true;
                seed_unit_expression(&mut self.ui);
                self.push_log("info", "unit_input", "Seeded expression: 100 + 50 * 2 (press Enter to evaluate)");
            }
            "app.hotkey_changed" => {
                if let Some(v) = action.arg_str(0) {
                    self.hotkey_val = v.to_string();
                    self.push_log("info", "hotkey_input", format!("Shortcut -> {v}"));
                }
            }
            "app.hotkey_clear" => {
                self.hotkey_val.clear();
                self.push_log("info", "hotkey_input", "Shortcut cleared");
            }
            "app.search_changed" => {
                if let Some(v) = action.arg_str(0) {
                    self.search_query = v.to_string();
                    self.push_log("info", "search_filter_bar", format!("Query -> \"{v}\""));
                }
            }
            "app.search_filter_toggled" => {
                if let Some(f) = action.arg_str(0) {
                    if let Some(pos) = self.search_active_filters.iter().position(|x| x == f) {
                        self.search_active_filters.remove(pos);
                    } else {
                        self.search_active_filters.push(f.to_string());
                    }
                    self.push_log("info", "search_filter_bar", format!("Filter toggled: {f}"));
                }
            }

            // Tab 2 — Batch B
            "app.tooltip_toggle" => {
                self.tooltip_open = !self.tooltip_open;
                self.push_log("info", "tooltip", format!("TooltipCard open={}", self.tooltip_open));
            }
            "app.open_alert" => {
                self.alert_open = true;
                self.push_log("warn", "alert_dialog", "Opened AlertDialog");
            }
            "app.alert_confirm" => {
                self.alert_open = false;
                self.alert_status = "confirmed".into();
                self.push_log("ok", "alert_dialog", "AlertDialog confirmed");
            }
            "app.alert_cancel" => {
                self.alert_open = false;
                self.alert_status = "cancelled".into();
                self.push_log("warn", "alert_dialog", "AlertDialog cancelled");
            }
            "app.alert_close" => {
                self.alert_open = false;
                self.alert_status = "closed".into();
                self.push_log("info", "alert_dialog", "AlertDialog closed");
            }
            "app.notify_info" => self.push_notification("info", "Info: background indexing finished."),
            "app.notify_ok" => self.push_notification("ok", "Success: build artifacts verified."),
            "app.notify_warn" => self.push_notification("warn", "Warning: unsaved changes in shader."),
            "app.notify_danger" => self.push_notification("danger", "Error: failed to connect device."),
            "app.notif_click" => {
                if let Some(id) = action.arg_str(0) {
                    self.push_log("info", "notification_stack", format!("Clicked notification {id}"));
                }
            }
            "app.notif_close" => {
                if let Some(id) = action.arg_str(0) {
                    self.notifications.retain(|m| m.get("id").and_then(UiValue::as_str) != Some(id));
                    self.push_log("info", "notification_stack", format!("Closed notification {id}"));
                }
            }
            "app.split_dd_primary" => {
                self.push_log("ok", "split_dropdown_panel", "Primary action: Deploy Build");
            }
            "app.split_dd_toggle" => {
                self.split_dd_open = !self.split_dd_open;
                self.bindings_dirty = true;
            }
            "app.split_dd_select" => {
                self.split_dd_open = false;
                let v = action.arg_str(0).unwrap_or("?");
                self.push_log("info", "split_dropdown_panel", format!("Selected dropdown item: {v}"));
            }
            "app.split_dd_close" => {
                self.split_dd_open = false;
                self.bindings_dirty = true;
            }
            "app.drawer_panel_toggle" => {
                self.drawer_panel_collapsed = !self.drawer_panel_collapsed;
                self.push_log("info", "drawer_panel", format!("collapsed={}", self.drawer_panel_collapsed));
            }
            "app.toggle_floating" => {
                self.float_open = !self.float_open;
                self.push_log("info", "floating_panel", format!("open={}", self.float_open));
            }
            "app.float_moved" => {
                if let Some(UiValue::Tuple(t)) = action.args.first() {
                    if let (Some(x), Some(y)) = (t.first().and_then(UiValue::as_f32), t.get(1).and_then(UiValue::as_f32)) {
                        self.float_x = x;
                        self.float_y = y;
                        self.bindings_dirty = true;
                    }
                }
            }
            "app.float_resized" => {
                if let Some(UiValue::Tuple(t)) = action.args.first() {
                    if let (Some(w), Some(h)) = (t.first().and_then(UiValue::as_f32), t.get(1).and_then(UiValue::as_f32)) {
                        self.float_w = w;
                        self.float_h = h;
                        self.bindings_dirty = true;
                    }
                }
            }
            "app.float_closed" => {
                self.float_open = false;
                self.push_log("info", "floating_panel", "Floating panel closed");
            }
            "app.open_radial" => {
                self.radial_open = true;
                let ax = self.last_cursor.x.clamp(120.0, (self.win_size.width - 120.0).max(120.0));
                let ay = self.last_cursor.y.clamp(120.0, (self.win_size.height - 120.0).max(120.0));
                if let Some(rid) = self.ui.tree.by_id("radial_menu") {
                    if let Some(node) = self.ui.tree.get_mut(rid) {
                        if let WidgetKind::RadialMenu(ref mut st) = node.widget {
                            st.anchor_pos = Some(Point::new(ax, ay));
                        }
                    }
                }
                self.push_log("info", "radial_menu", format!("Opened at ({ax:.0}, {ay:.0})"));
            }
            "app.radial_select" => {
                self.radial_open = false;
                let v = action.arg_str(0).unwrap_or("?");
                self.radial_status = v.to_string();
                self.push_log("ok", "radial_menu", format!("Selected -> {v}"));
            }
            "app.radial_close" => {
                self.radial_open = false;
                self.bindings_dirty = true;
            }
            "app.start_internal_drag" => {
                self.ui.begin_drag(
                    None,
                    DragPayload::Text("asset://hero_sprite.png".into()),
                    self.last_cursor,
                    "hero_sprite.png",
                );
                self.push_log("info", "drag_drop", "Internal drag started — release over drop_zone!");
            }
            "app.drop_received" => {
                let payload = action
                    .args
                    .first()
                    .map(UiValue::to_display_string)
                    .unwrap_or_else(|| "(empty)".into());
                self.drop_status = format!("Dropped: {payload}");
                self.push_log("ok", "drop_zone", format!("Dropped payload -> {payload}"));
            }
            "app.path_changed" => {
                if let Some(p) = action.arg_str(0) {
                    self.path_val = p.to_string();
                    self.push_log("info", "path_bar", format!("Path -> {p}"));
                }
            }
            "app.path_selected" => {
                if let Some(p) = action.arg_str(0) {
                    self.path_val = p.to_string();
                    self.push_log("info", "path_bar", format!("Crumb selected -> {p}"));
                }
            }
            "app.page_changed" => {
                if let Some(p) = action.arg_f32(0) {
                    self.page_num = (p.round() as usize).clamp(1, 12);
                    self.push_log("info", "pagination", format!("Page -> {}", self.page_num));
                }
            }
            "app.wizard_selected" => {
                if let Some(s) = action.arg_f32(0) {
                    self.wizard_step = (s.round() as usize).min(3);
                    self.push_log("info", "wizard_steps", format!("Step -> {}", self.wizard_step));
                }
            }

            // Tab 3 — Batch C
            "app.grid_selected" => {
                let sel = action.args.first().map(UiValue::to_display_string).unwrap_or_default();
                self.grid_status = format!("1024 items · selected: {sel}");
                self.push_log("info", "virtual_grid", format!("Selected -> {sel}"));
            }
            "app.grid_ctx" => {
                let sel = action.args.first().map(UiValue::to_display_string).unwrap_or_default();
                self.push_log("info", "virtual_grid", format!("Context menu on {sel}"));
            }
            "app.curve_changed" => {
                let summary = action.args.first().map(UiValue::to_display_string).unwrap_or_default();
                self.curve_status = "updated".into();
                self.push_log("info", "curve_editor", format!("Curve changed: {summary}"));
            }
            "app.ng_connect" => {
                let info = action.args.first().map(UiValue::to_display_string).unwrap_or_default();
                self.push_log("ok", "node_graph", format!("Connected: {info}"));
            }
            "app.ng_disconnect" => {
                let info = action.args.first().map(UiValue::to_display_string).unwrap_or_default();
                self.push_log("warn", "node_graph", format!("Disconnected: {info}"));
            }
            "app.ng_select" => {
                let info = action.args.first().map(UiValue::to_display_string).unwrap_or_default();
                self.ng_status = format!("sel: {info}");
                self.push_log("info", "node_graph", format!("Selected: {info}"));
            }
            "app.ng_move" => {
                self.bindings_dirty = true;
            }
            "app.history_selected" => {
                if let Some(i) = action.arg_f32(0) {
                    self.history_idx = (i.round() as usize).min(self.history_items.len().saturating_sub(1));
                    self.push_log("info", "history_list", format!("Jumped to step #{}", self.history_idx + 1));
                }
            }
            "app.history_undo" => {
                if self.history_idx > 0 {
                    self.history_idx -= 1;
                    self.push_log("info", "history_list", format!("Undo -> step #{}", self.history_idx + 1));
                }
            }
            "app.history_redo" => {
                if self.history_idx + 1 < self.history_items.len() {
                    self.history_idx += 1;
                    self.push_log("info", "history_list", format!("Redo -> step #{}", self.history_idx + 1));
                }
            }
            "app.history_push" => {
                self.history_seq += 1;
                self.history_items.truncate(self.history_idx + 1);
                let label = format!("Edit Action #{}", self.history_seq);
                self.history_items.push(map_item(&[
                    ("label", s_val(&label)),
                    ("time", s_val(format!("{:.0}s", self.elapsed))),
                    ("icon", s_val("edit")),
                ]));
                self.history_idx = self.history_items.len() - 1;
                self.push_log("ok", "history_list", format!("Pushed \"{label}\""));
            }

            // Tab 4 — Phase 1 Infra
            "app.dock_select" => {
                let id = action.arg_str(0).unwrap_or("?");
                self.dock_status = format!("active: {id}");
                self.push_log("info", "dock_space", format!("Selected tab -> {id}"));
            }
            "app.dock_close" => {
                let id = action.arg_str(0).unwrap_or("?");
                self.dock_status = format!("closed: {id}");
                self.push_log("warn", "dock_space", format!("Closed tab -> {id}"));
            }
            "app.p1_input_changed" => {
                if let Some(v) = action.arg_str(0) {
                    self.p1_input = v.to_string();
                    self.bindings_dirty = true;
                }
            }
            "app.p1_textarea_changed" => {
                if let Some(v) = action.arg_str(0) {
                    self.p1_textarea = v.to_string();
                    self.bindings_dirty = true;
                }
            }
            "app.p1_code_changed" => {
                if let Some(v) = action.arg_str(0) {
                    self.p1_code = v.to_string();
                    self.bindings_dirty = true;
                }
            }
            "app.open_focus_dialog" => {
                self.focus_dialog_open = true;
                self.push_log("info", "focus_trap", "Opened modal dialog (Tab traps inside, Escape closes)");
            }
            "app.close_focus_dialog" => {
                self.focus_dialog_open = false;
                self.push_log("info", "focus_trap", "Closed modal dialog & restored focus");
            }
            "app.focus_stop" => {
                let n = action.arg_f32(0).unwrap_or(0.0).round() as i32;
                self.push_log("info", "focus", format!("Activated Focus Stop {n}"));
            }
            "app.p1_toggle_changed" => {
                self.p1_toggle = action.arg_bool(0).unwrap_or(!self.p1_toggle);
                self.push_log("info", "focus", format!("Toggle -> {}", self.p1_toggle));
            }
            "app.p1_check_changed" => {
                self.p1_check = action.arg_bool(0).unwrap_or(!self.p1_check);
                self.push_log("info", "focus", format!("Checkbox -> {}", self.p1_check));
            }
            "app.modal_input_changed" => {
                if let Some(v) = action.arg_str(0) {
                    self.modal_input = v.to_string();
                    self.bindings_dirty = true;
                }
            }

            // Console
            "app.clear_logs" => {
                self.event_logs.clear();
                self.last_event = "Logs cleared".into();
                self.bindings_dirty = true;
            }

            _ => {}
        }
    }
}

impl TesseraApp for ComponentShowcaseApp {
    fn init(&mut self, window: &WindowController, _renderer: &mut Renderer) {
        self.ui.set_clipboard(window.clipboard());
        let snap = self.ui.hit_snapshot();
        window.set_hit_test(move |p, s, m| snap.read().unwrap().classify(p, s, m));
    }

    fn on_modifiers(&mut self, modifiers: Modifiers, _window: &WindowController) {
        self.ui.on_modifiers(modifiers);
    }

    fn on_ime(&mut self, event: ImeEvent, window: &WindowController) {
        let (_, actions) = self.ui.on_ime(event, &self.bindings);
        for a in actions {
            self.handle_action(a, window);
        }
    }

    fn on_file_drop(&mut self, event: FileDropEvent, window: &WindowController) {
        let (_, actions) = self.ui.on_file_drop(event, &self.bindings);
        for a in actions {
            self.handle_action(a, window);
        }
    }

    fn on_pointer(&mut self, event: PointerEvent, window: &WindowController) {
        if let PointerEvent::Moved(pos) | PointerEvent::Pressed { position: pos, .. } | PointerEvent::Released { position: pos, .. } = event {
            self.last_cursor = pos;
        }
        let (_, actions) = self.ui.on_pointer(event, &self.bindings);
        for a in actions {
            self.handle_action(a, window);
        }
    }

    fn on_key(&mut self, key: Key, state: KeyState, window: &WindowController) {
        let (_, actions) = self.ui.on_key(key, state, &self.bindings);
        for a in actions {
            self.handle_action(a, window);
        }
    }

    fn update_with_measurer(
        &mut self,
        ctx: &mut FrameContext<'_>,
        measurer: &dyn TextMeasurer,
    ) -> bool {
        self.elapsed = ctx.time;
        self.win_size = ctx.size;
        if ctx.dt > 0.0005 {
            let inst_fps = (1.0 / ctx.dt).clamp(15.0, 240.0);
            self.fps_smooth = self.fps_smooth * 0.92 + inst_fps * 0.08;
        }
        if self.close_requested {
            ctx.should_close = true;
            return false;
        }

        if ctx.system_appearance_changed {
            self.sys_appearance = ctx.system_appearance;
            self.is_dark = ctx.system_appearance.is_dark;
            self.pending_radial_origin = Some(Point::new(ctx.size.width * 0.5, 24.0));
            self.apply_theme(Some(ctx.window));
        }

        if let Some(origin) = self.pending_radial_origin.take() {
            ctx.start_radial_transition(origin);
        }

        let mut anim = false;

        if self.toast_open {
            self.toast_timer = (self.toast_timer - ctx.dt).max(0.0);
            if self.toast_timer <= 0.0 {
                self.toast_open = false;
            }
            self.bindings_dirty = true;
            anim = true;
        }

        let now_max = ctx.window.is_snapped_or_maximized();
        if now_max != self.is_maximized {
            self.is_maximized = now_max;
            self.bindings_dirty = true;
        }

        if self.bindings_dirty {
            self.sync_bindings();
            self.bindings_dirty = false;
            self.last_fps_push = self.elapsed;
        } else if (self.elapsed - self.last_fps_push) >= 0.35 {
            self.bindings
                .set_str("app.fps_label", format!("{:.0} FPS · GPU", self.fps_smooth));
            self.last_fps_push = self.elapsed;
        }

        anim |= self
            .ui
            .update_with_measurer(ctx.dt, ctx.size, &self.bindings, measurer);

        if self.unit_expr_needs_seed && self.ui.tree.by_id("unit_expr").is_some() {
            seed_unit_expression(&mut self.ui);
            self.unit_expr_needs_seed = false;
            anim = true;
        }
        if self.node_graph_needs_seed && self.ui.tree.by_id("node_graph").is_some() {
            seed_node_graph(&mut self.ui);
            self.node_graph_needs_seed = false;
            anim = true;
        }

        ctx.window.set_cursor(self.ui.cursor_icon());
        anim
    }

    fn render(&mut self, _ctx: &FrameContext<'_>, painter: &mut Painter<'_>) {
        let shaders = HashMap::new();
        self.ui.render(painter, &shaders, |_name, _rect, _p| {});
    }
}

fn main() {
    let app = ComponentShowcaseApp::new();
    let sys = query_system_appearance();
    let config = WindowConfig::new("Tessera Component Showcase")
        .with_size(1280.0, 820.0)
        .with_min_size(920.0, 620.0)
        .with_chrome(ChromeMode::CustomBorderless)
        .with_corners(WindowCorners::Round)
        .with_native_border(NativeBorder::Hidden)
        .with_dark_mode(sys.is_dark);

    tessera::run(config, app);
}
