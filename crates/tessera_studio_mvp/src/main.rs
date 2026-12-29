#![cfg_attr(windows, windows_subsystem = "windows")]

use std::collections::HashMap;
use std::path::PathBuf;

use tessera::prelude::*;

const FALLBACK_EDITOR_TESS: &str = include_str!("../ui/editor.tess");

#[derive(Clone, Debug)]
struct DesignNode {
    id: String,
    kind: String,
    label: String,
    w: f32,
    h: f32,
    radius: f32,
    gap: f32,
    bg: Color,
    depth: usize,
}

struct StudioApp {
    ui: TessRuntime,
    bindings: Bindings,
    shaders: HashMap<String, ShaderId>,
    sys_appearance: SystemAppearance,
    is_dark_mode: bool,
    is_maximized: bool,
    close_requested: bool,
    nodes: Vec<DesignNode>,
    next_id: usize,
    selected_idx: usize,
    toast_open: bool,
    toast_timer: f32,
    toast_msg: String,
    status_text: String,
    elapsed: f32,
    last_fps_push: f32,
    fps_smooth: f32,
    bindings_dirty: bool,
}

impl StudioApp {
    fn new() -> Self {
        let tess_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui").join("editor.tess");
        let ui = if tess_path.exists() {
            TessRuntime::from_file(&tess_path)
                .unwrap_or_else(|_| TessRuntime::from_source(FALLBACK_EDITOR_TESS).expect("fallback editor.tess"))
        } else {
            TessRuntime::from_source(FALLBACK_EDITOR_TESS).expect("fallback editor.tess")
        };
        let sys_appearance = query_system_appearance();
        let initial_nodes = vec![
            DesignNode { id: "node_1".into(), kind: "text".into(), label: "Merhaba Tessera".into(), w: 0.0, h: 28.0, radius: 0.0, gap: 8.0, bg: Color::hex(0x6D7AF2), depth: 0 },
            DesignNode { id: "node_2".into(), kind: "input".into(), label: "Kullanıcı adı...".into(), w: 240.0, h: 36.0, radius: 8.0, gap: 8.0, bg: Color::hex(0x2B3252), depth: 0 },
            DesignNode { id: "node_3".into(), kind: "button".into(), label: "Kaydet".into(), w: 140.0, h: 36.0, radius: 8.0, gap: 8.0, bg: Color::hex(0x6D7AF2), depth: 0 },
        ];
        let mut app = Self {
            ui, bindings: Bindings::new(), shaders: HashMap::new(),
            sys_appearance, is_dark_mode: sys_appearance.is_dark, is_maximized: false, close_requested: false,
            nodes: initial_nodes, next_id: 4, selected_idx: 2,
            toast_open: false, toast_timer: 0.0, toast_msg: String::new(),
            status_text: "Hazır · Paletten bileşen ekleyip output.tess olarak dışa aktarabilirsin.".into(),
            elapsed: 0.0, last_fps_push: -1.0, fps_smooth: 120.0, bindings_dirty: true,
        };
        app.apply_theme(None);
        app.sync_bindings();
        app
    }

    fn apply_theme(&mut self, window: Option<&WindowController>) {
        let theme = Theme::from_system_color(self.sys_appearance.accent, self.is_dark_mode, true);
        let is_dark = theme.is_dark;
        self.bindings.apply_theme(theme);
        if let Some(w) = window { w.set_dark_mode(is_dark); }
    }

    fn generate_tess(&self) -> String {
        let mut out = String::from("// Tessera Studio tarafından üretildi\nwindow(\"Yeni Uygulama\") {\n    theme: \"system\"\n    bg: theme.surface_low\n\n    col {\n        padding: (20, 20)\n        gap: 12\n\n");
        for n in &self.nodes {
            let hex = format!("#{:02X}{:02X}{:02X}", (n.bg.r * 255.0).round() as u8, (n.bg.g * 255.0).round() as u8, (n.bg.b * 255.0).round() as u8);
            match n.kind.as_str() {
                "button" => out.push_str(&format!("        button(\"{}\") {{ w: {}, h: {}, radius: {}, bg: {} }}\n", n.label, n.w.round(), n.h.round(), n.radius.round(), hex)),
                "text" => out.push_str(&format!("        text(\"{}\") {{ size: 14, color: {} }}\n", n.label, hex)),
                "input" => out.push_str(&format!("        input(app.value) {{ w: {}, h: {}, placeholder: \"{}\" }}\n", n.w.round(), n.h.round(), n.label)),
                "toggle" => out.push_str(&format!("        toggle(app.enabled) {{ label: \"{}\" }}\n", n.label)),
                "slider" => out.push_str(&format!("        slider(app.amount) {{ label: \"{}\", min: 0, max: 100 }}\n", n.label)),
                "badge" => out.push_str(&format!("        badge(\"{}\") {{ h: {}, radius: {}, bg: {}, color: #FFFFFF }}\n", n.label, n.h.round(), n.radius.round(), hex)),
                "callout" => out.push_str(&format!("        callout(\"{}\") {{ variant: \"info\", description: \"Açıklama metni\" }}\n", n.label)),
                "row" | "col" | "surface" => out.push_str(&format!("        {} {{ h: {}, gap: {}, radius: {}, bg: {} }}\n", n.kind, n.h.round(), n.gap.round(), n.radius.round(), hex)),
                _ => out.push_str("        spacer()\n"),
            }
        }
        out.push_str("    }\n}\n");
        out
    }

    fn sync_bindings(&mut self) {
        let code = self.generate_tess();
        let b = &mut self.bindings;
        b.set_str("app.mode_label", if self.is_dark_mode { "Koyu" } else { "Açık" });
        b.set_num("app.win_radius", if self.is_maximized { 0.0 } else { 10.0 });
        b.set_str("app.node_count_label", format!("{} bileşen", self.nodes.len()));
        b.set_str("app.generated_tess", code);
        b.set_str("app.status_text", self.status_text.clone());
        b.set_str("app.fps_label", format!("{:.0} FPS · GPU", self.fps_smooth));
        b.set_bool("app.toast_open", self.toast_open);
        b.set_str("app.toast_msg", self.toast_msg.clone());
        b.set_num("app.toast_progress", (self.toast_timer / 3.0).clamp(0.0, 1.0) as f64);
        let tree_items: Vec<HashMap<String, UiValue>> = self.nodes.iter().map(|n| {
            let mut m = HashMap::new();
            m.insert("id".into(), UiValue::String(n.id.clone()));
            m.insert("label".into(), UiValue::String(format!("{} — {}", n.kind, n.label)));
            m.insert("depth".into(), UiValue::Number(n.depth as f64));
            m.insert("is_dir".into(), UiValue::Bool(matches!(n.kind.as_str(), "row" | "col" | "surface")));
            m.insert("expanded".into(), UiValue::Bool(true));
            m
        }).collect();
        b.set_list("app.tree_items", tree_items);
        if let Some(sel) = self.nodes.get(self.selected_idx) {
            b.set_str("app.selected_id", sel.id.clone());
            b.set_str("app.sel_kind_label", sel.kind.clone());
            b.set_str("app.sel_label", sel.label.clone());
            b.set_num("app.sel_w", sel.w as f64);
            b.set_num("app.sel_h", sel.h as f64);
            b.set_num("app.sel_radius", sel.radius as f64);
            b.set_num("app.sel_gap", sel.gap as f64);
            b.set_color("app.sel_color", sel.bg);
        } else {
            b.set_str("app.selected_id", "");
            b.set_str("app.sel_kind_label", "yok");
        }
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast_msg = msg.into();
        self.toast_open = true;
        self.toast_timer = 3.0;
        self.status_text = self.toast_msg.clone();
    }

    fn handle_action(&mut self, act: ActionEvent, window: &WindowController) {
        self.bindings_dirty = true;
        match act.name.as_str() {
            "app.win_minimize" => window.minimize(),
            "app.win_maximize" => window.toggle_maximize(),
            "app.win_close" => self.close_requested = true,
            "app.toggle_dark_mode" => { self.is_dark_mode = !self.is_dark_mode; self.apply_theme(Some(window)); }
            "app.add_node" => {
                let kind = act.arg_str(0).unwrap_or("button").to_string();
                let id = format!("node_{}", self.next_id);
                self.next_id += 1;
                let (label, w, h, r, bg) = match kind.as_str() {
                    "button" => ("Yeni Buton", 140.0, 36.0, 8.0, Color::hex(0x6D7AF2)),
                    "text" => ("Yeni Başlık", 0.0, 26.0, 0.0, Color::hex(0x2B3252)),
                    "input" => ("Metin girin...", 220.0, 36.0, 8.0, Color::hex(0x3B4261)),
                    "toggle" => ("Ayar", 180.0, 32.0, 16.0, Color::hex(0x2FA378)),
                    "slider" => ("Değer", 220.0, 36.0, 8.0, Color::hex(0x6D7AF2)),
                    "badge" => ("Yeni", 72.0, 22.0, 11.0, Color::hex(0xDF6EA9)),
                    "callout" => ("Bilgi Kartı", 280.0, 56.0, 10.0, Color::hex(0x2C9AD4)),
                    "row" => ("Yatay Kutu", 280.0, 54.0, 8.0, Color::hex(0x23283D)),
                    "col" => ("Dikey Kutu", 280.0, 68.0, 8.0, Color::hex(0x23283D)),
                    _ => ("Kart Yüzey", 260.0, 60.0, 10.0, Color::hex(0x2B3252)),
                };
                self.nodes.push(DesignNode { id, kind, label: label.into(), w, h, radius: r, gap: 8.0, bg, depth: 0 });
                self.selected_idx = self.nodes.len() - 1;
                self.status_text = format!("Bileşen eklendi (toplam {}).", self.nodes.len());
            }
            "app.select_node" => { if let Some(id) = act.arg_str(0) { if let Some(i) = self.nodes.iter().position(|n| n.id == id) { self.selected_idx = i; } } }
            "app.delete_selected" => { if self.selected_idx < self.nodes.len() { let removed = self.nodes.remove(self.selected_idx); self.selected_idx = self.selected_idx.min(self.nodes.len().saturating_sub(1)); self.show_toast(format!("Silindi: {}", removed.label)); } }
            "app.move_up" => { if self.selected_idx > 0 && self.selected_idx < self.nodes.len() { self.nodes.swap(self.selected_idx, self.selected_idx - 1); self.selected_idx -= 1; } }
            "app.move_down" => { if self.selected_idx + 1 < self.nodes.len() { self.nodes.swap(self.selected_idx, self.selected_idx + 1); self.selected_idx += 1; } }
            "app.set_sel_label" => { if let (Some(n), Some(s)) = (self.nodes.get_mut(self.selected_idx), act.arg_str(0)) { n.label = s.to_string(); } }
            "app.set_sel_w" => { if let (Some(n), Some(v)) = (self.nodes.get_mut(self.selected_idx), act.arg_f32(0)) { n.w = v.max(0.0); } }
            "app.set_sel_h" => { if let (Some(n), Some(v)) = (self.nodes.get_mut(self.selected_idx), act.arg_f32(0)) { n.h = v.max(20.0); } }
            "app.set_sel_radius" => { if let (Some(n), Some(v)) = (self.nodes.get_mut(self.selected_idx), act.arg_f32(0)) { n.radius = v.clamp(0.0, 32.0); } }
            "app.set_sel_gap" => { if let (Some(n), Some(v)) = (self.nodes.get_mut(self.selected_idx), act.arg_f32(0)) { n.gap = v.clamp(0.0, 40.0); } }
            "app.set_sel_color" => { if let (Some(n), Some(c)) = (self.nodes.get_mut(self.selected_idx), act.args.first().and_then(UiValue::as_color)) { n.bg = c; } }
            "app.save_tess" => {
                match std::fs::write("output.tess", self.generate_tess()) {
                    Ok(_) => self.show_toast("Kaydedildi: output.tess"),
                    Err(e) => self.show_toast(format!("Kayıt hatası: {e}")),
                }
            }
            "app.close_toast" => { self.toast_open = false; self.toast_timer = 0.0; }
            _ => {}
        }
    }

    fn render_ui(&self, painter: &mut Painter<'_>) {
        let primary = self.bindings.get("theme.primary").and_then(UiValue::as_color).unwrap_or(Color::hex(0x6D7AF2));
        let text_col = self.bindings.get("theme.on_surface").and_then(UiValue::as_color).unwrap_or(Color::WHITE);
        let muted = self.bindings.get("theme.on_surface_muted").and_then(UiValue::as_color).unwrap_or(Color::hex(0x8892B0));
        let border = self.bindings.get("theme.outline_subtle").and_then(UiValue::as_color).unwrap_or(Color::hexa(0xFFFFFF22));
        self.ui.render(painter, &self.shaders, |slot, vp, p| {
            if slot != "designer_canvas" { return; }
            let mut y = vp.y + 18.0;
            let pad_x = 20.0;
            let max_w = (vp.width - pad_x * 2.0).max(120.0);
            for (i, n) in self.nodes.iter().enumerate() {
                let h = n.h.max(24.0);
                let w = if n.w <= 1.0 { max_w } else { n.w.min(max_w) };
                let r = Rect::new(vp.x + pad_x, y, w, h);
                let fill = match n.kind.as_str() {
                    "button" | "badge" => n.bg,
                    "input" => n.bg.with_alpha(0.28),
                    "callout" => n.bg.with_alpha(0.22),
                    "text" => Color::TRANSPARENT,
                    _ => n.bg.with_alpha(0.35),
                };
                if fill.a > 0.01 { p.quad(r).fill(fill).border(1.0, border).radius(n.radius).draw(); }
                let fg = match n.kind.as_str() { "button" | "badge" => Color::WHITE, _ => text_col };
                p.text_left_center(&n.label, Rect::new(r.x + 12.0, r.y, (r.width - 24.0).max(10.0), r.height), 12.5, fg, FontKind::Regular);
                if i == self.selected_idx {
                    p.stroke_rounded(r.inset(-2.0), (n.radius + 2.0).max(4.0), Border::new(2.0, primary));
                    p.text_left_center(&format!("[{}]", n.kind), Rect::new(r.x, r.y - 14.0, 90.0, 14.0), 9.5, primary, FontKind::Mono);
                }
                y += h + n.gap.max(8.0) + 6.0;
                if y > vp.bottom() - 10.0 { break; }
            }
            if self.nodes.is_empty() { p.text_centered("Sol paletten bileşen ekleyerek başlayın.", vp, 13.0, muted, FontKind::Regular); }
        });
    }
}

impl TesseraApp for StudioApp {
    fn init(&mut self, window: &WindowController, _renderer: &mut Renderer) {
        let snap = self.ui.hit_snapshot();
        window.set_hit_test(move |pos, size, is_maximized| snap.read().map(|s| s.classify(pos, size, is_maximized)).unwrap_or(HitTestRegion::Client));
    }
    fn on_pointer(&mut self, event: PointerEvent, window: &WindowController) {
        let (_, actions) = self.ui.on_pointer(event, &self.bindings);
        for act in actions { self.handle_action(act, window); }
        window.set_cursor(self.ui.cursor_icon());
    }
    fn on_key(&mut self, key: Key, state: KeyState, window: &WindowController) {
        let (_, actions) = self.ui.on_key(key, state, &self.bindings);
        for act in actions { self.handle_action(act, window); }
    }
    fn update_with_measurer(&mut self, ctx: &mut FrameContext<'_>, measurer: &dyn TextMeasurer) -> bool {
        self.elapsed = ctx.time;
        if ctx.dt > 0.0005 { let inst_fps = (1.0 / ctx.dt).clamp(15.0, 240.0); self.fps_smooth = self.fps_smooth * 0.92 + inst_fps * 0.08; }
        if self.close_requested { ctx.should_close = true; return false; }
        if self.toast_open { self.toast_timer = (self.toast_timer - ctx.dt).max(0.0); if self.toast_timer <= 0.0 { self.toast_open = false; } self.bindings_dirty = true; }
        let now_max = ctx.window.is_snapped_or_maximized();
        if now_max != self.is_maximized { self.is_maximized = now_max; self.bindings_dirty = true; }
        if self.bindings_dirty { self.sync_bindings(); self.bindings_dirty = false; self.last_fps_push = self.elapsed; }
        else if (self.elapsed - self.last_fps_push) >= 0.35 { self.bindings.set_str("app.fps_label", format!("{:.0} FPS · GPU", self.fps_smooth)); self.last_fps_push = self.elapsed; }
        let anim = self.ui.update_with_measurer(ctx.dt, ctx.size, &self.bindings, measurer);
        ctx.window.set_cursor(self.ui.cursor_icon());
        anim || self.toast_open
    }
    fn render(&mut self, _ctx: &FrameContext<'_>, painter: &mut Painter<'_>) { self.render_ui(painter); }
}

fn main() {
    let app = StudioApp::new();
    let sys = query_system_appearance();
    let config = WindowConfig::new("Tessera Studio — Visual .tess Editor")
        .with_size(1260.0, 780.0).with_min_size(940.0, 580.0)
        .with_chrome(ChromeMode::CustomBorderless).with_corners(WindowCorners::Round)
        .with_native_border(NativeBorder::Hidden).with_dark_mode(sys.is_dark);
    tessera::run(config, app);
}
