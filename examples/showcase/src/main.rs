#![cfg_attr(windows, windows_subsystem = "windows")]

//! Tessera Kitchen-Sink Showcase & Animation Lab
//!
//! Fast (<100ms startup), 120 FPS pure-GPU showcase of EVERY Tessera widget,
//! 4 pastel themes, custom WGSL shader, live `.tess` hot-reload, and 5-spring physics lab.

use std::collections::HashMap;
use std::path::PathBuf;

use tessera::prelude::*;

const FALLBACK_TESS: &str = include_str!("../ui/showcase.tess");

/// Silky layered aurora glass WGSL shader with luminous ribbons, subtle grid, and cursor spotlight.
const PASTEL_SILK_WGSL: &str = r#"
@fragment
fn fs_main(in: ShaderInput) -> @location(0) vec4<f32> {
    let mask = tessera_sdf_alpha(in);
    if (mask <= 0.001) {
        discard;
    }
    let uv = in.uv;
    let t = u.time * 0.55;
    let cursor_uv = (u.cursor - u.rect.xy) / max(u.rect.zw, vec2<f32>(1.0));
    let aspect = vec2<f32>(u.rect.z / max(u.rect.w, 1.0), 1.0);
    let d = length((uv - cursor_uv) * aspect);
    let spot = exp(-d * 3.4) * 0.34;

    let c1 = u.params1.rgb;
    let c2 = u.params2.rgb;
    let is_light = u.params0.x;

    // Flowing watercolor silk ribbons (luminous pastel on light themes, velvety deep dusk on dark)
    let ribbon1 = sin(uv.x * 4.2 + t * 0.9 + sin(uv.y * 3.1 - t * 0.6)) * 0.5 + 0.5;
    let ribbon2 = cos(uv.y * 3.6 - t * 0.75 + sin(uv.x * 2.8 + t * 0.45)) * 0.5 + 0.5;
    let crest = pow(sin((uv.x * 2.4 - uv.y * 1.8) * 2.5 + t) * 0.5 + 0.5, 2.4);

    // Calibrated in linear space for sRGB swapchain so Velvet Dusk stays deep and luminous
    let dark_base = vec3<f32>(0.014, 0.016, 0.032);
    let dark_col = dark_base
        + mix(c1 * 0.055, c2 * 0.075, ribbon1 * 0.6 + ribbon2 * 0.4)
        + mix(c1, c2, ribbon2) * crest * 0.11
        + mix(c1, c2, 0.5) * spot * 0.24;
    let light_base = mix(vec3<f32>(0.95, 0.94, 0.99), mix(c1, c2, ribbon1), 0.28 + ribbon2 * 0.24);
    let light_col = mix(light_base, mix(c1, c2, 1.0 - uv.x), crest * 0.24 + spot * 0.50);
    var col = mix(dark_col, light_col, clamp(is_light, 0.0, 1.0));

    // Delicate geometric micro-grid shimmer
    let grid_px = abs(fract((in.local_px / max(u.scale, 1.0)) / 24.0) - 0.5);
    let grid_line = smoothstep(0.475, 0.5, max(grid_px.x, grid_px.y));
    let dark_scale = mix(0.32, 1.0, clamp(is_light, 0.0, 1.0));
    col += mix(c1, c2, uv.x) * grid_line * 0.055 * dark_scale;

    // Soft glass top sheen + luminous inner rim
    let sheen = pow(max(1.0 - uv.y * 2.1, 0.0), 2.4) * mix(0.035, 0.14, clamp(is_light, 0.0, 1.0));
    col += vec3<f32>(sheen);
    let dist = tessera_sdf_dist(in);
    let rim = smoothstep(-2.2 * u.scale, 0.0, dist) * mix(0.09, 0.24, clamp(is_light, 0.0, 1.0));
    col += mix(c1, c2, uv.x) * rim;

    return vec4<f32>(col, mask);
}
"#;

struct ToastItem {
    id: u64,
    text: String,
    kind: String,
    created_at: f32,
    expires_at: f32,
}

struct ShowcaseApp {
    ui: TessRuntime,
    bindings: Bindings,
    shaders: HashMap<String, ShaderId>,

    page: usize,
    theme_id: usize,
    sys_appearance: SystemAppearance,
    is_dark_mode: bool,
    pastel_filter: bool,
    reveal_light: bool,
    density_idx: usize,
    nav_collapsed: bool,
    morph_state: u8, // 0=idle, 1=loading, 2=done
    morph_timer: f32,
    modal_title: String,
    modal_body: String,
    kit_acc_open: bool,
    kit_toast_open: bool,
    kit_toast_timer: f32,
    kit_toast_duration: f32,
    kit_toast_msg: String,
    kit_toast_action: String,
    last_pointer_pos: Point,
    pending_radial_origin: Option<Point>,
    tab_underline: bool,
    win_corner_mode: usize,
    win_border_w: f32,
    is_maximized: bool,
    workspace_h: f32,
    toast_pos: usize, // 0 = bottom_right (default), 1 = top_right, 2 = bottom_center
    modal_open: bool,
    drawer_open: bool,
    popover_open: bool,
    ctx_open: bool,
    ctx_pos: (f32, f32),
    callout_visible: bool,

    // Stage 2 widget states
    select_lang: String,
    select_open_preview: bool,
    stepper_cols: f32,
    stepper_radius: f32,
    chip_selected: [bool; 3],
    form_notes: String,

    // Stage 3: File Explorer & Code Editor states
    cmd_open: bool,
    split_sidebar: f32,
    split_editor_v: f32,
    tree_expanded: [bool; 3],
    selected_file: String,
    active_tab: String,
    open_tabs: Vec<(String, String, bool)>, // (id, label, dirty)
    sort_col: String,
    sort_asc: bool,
    selected_rows: Vec<String>,
    code_content: String,
    code_lang: String,
    code_line: usize,
    modifiers: Modifiers,

    // Stage 4: Drawing Program & Game Engine Studio states
    active_tool: String,
    brush_color: Color,
    brush_size: f32,
    obj_pos: [f32; 3],
    uv_offset: [f32; 2],
    active_layer: String,
    layers: Vec<(String, String, bool, bool, f32, Color)>,
    playhead: f32,
    playing: bool,
    log_filter: String,
    logs: Vec<(String, String, String, String)>,

    // Controls state
    slider_a: f32,
    slider_b: f32,
    progress_val: f32,
    opt_vsync: bool,
    opt_motion: bool,
    opt_morph: bool,
    opt_glow: bool,
    chk_a: bool,
    chk_b: bool,
    chk_c: bool,
    plan: usize,

    // Accordion state
    acc_open: [bool; 2],

    // Form state
    form_name: String,
    form_desc: String,
    form_search: String,

    // Animation Lab: 5 live physics springs racing side-by-side!
    race_target: f32,
    race_springs: [Spring; 5],

    // Toasts
    next_toast_id: u64,
    toasts: Vec<ToastItem>,

    // Runtime stats
    elapsed: f32,
    last_fps_push: f32,
    fps_smooth: f32,
    bindings_dirty: bool,
    close_requested: bool,
}

impl ShowcaseApp {
    fn new() -> Self {
        let tess_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui").join("showcase.tess");
        let ui = if tess_path.exists() {
            TessRuntime::from_file(&tess_path)
                .unwrap_or_else(|_| TessRuntime::from_source(FALLBACK_TESS).expect("fallback tess"))
        } else {
            TessRuntime::from_source(FALLBACK_TESS).expect("fallback tess")
        };

        let sys_appearance = query_system_appearance();
        let mut app = Self {
            ui,
            bindings: Bindings::new(),
            shaders: HashMap::new(),
            page: 0,
            theme_id: 0,
            sys_appearance,
            is_dark_mode: sys_appearance.is_dark,
            pastel_filter: true,
            reveal_light: false,
            density_idx: 1,
            nav_collapsed: false,
            morph_state: 0,
            morph_timer: 0.0,
            modal_title: "Değişiklikleri kaydet?".to_string(),
            modal_body: "Kapatmadan önce proje ayarlarını kaydetmek ister misin? Kaydedilmeyen düzenlemeler geri alınamaz.".to_string(),
            kit_acc_open: true,
            kit_toast_open: false,
            kit_toast_timer: 0.0,
            kit_toast_duration: 3.6,
            kit_toast_msg: "Öğe silindi".to_string(),
            kit_toast_action: "Geri Al".to_string(),
            last_pointer_pos: Point::new(600.0, 22.0),
            pending_radial_origin: None,
            tab_underline: false,
            win_corner_mode: 0,
            win_border_w: 1.0,
            is_maximized: false,
            workspace_h: 642.0,
            toast_pos: 0,
            modal_open: false,
            drawer_open: false,
            popover_open: false,
            ctx_open: false,
            ctx_pos: (360.0, 260.0),
            callout_visible: true,
            select_lang: "rust".to_string(),
            select_open_preview: false,
            stepper_cols: 4.0,
            stepper_radius: 12.0,
            chip_selected: [true, false, true],
            form_notes: "Tessera parlak pastel tasarım dili:\n- Ferah yüzeyler ve ince konturlar\n- Tatlı yay fiziği animasyonları".to_string(),
            cmd_open: false,
            split_sidebar: 0.24,
            split_editor_v: 0.58,
            tree_expanded: [true, true, false],
            selected_file: "runtime.rs".to_string(),
            active_tab: "runtime.rs".to_string(),
            open_tabs: vec![
                ("runtime.rs".into(), "runtime.rs".into(), true),
                ("showcase.tess".into(), "showcase.tess".into(), false),
                ("theme.rs".into(), "theme.rs".into(), false),
            ],
            sort_col: "name".to_string(),
            sort_asc: true,
            selected_rows: vec!["runtime.rs".to_string(), "widgets_editor.rs".to_string()],
            code_content: "// Tessera UI — Fine-Grained Reactive Spring Engine\npub struct SpringConfig {\n    pub stiffness: f32,\n    pub damping: f32,\n}\n\npub fn apply_pastel_theme(theme: &mut Theme) {\n    // Parlak pastel tasarım kimliği: ferah yüzeyler & ince konturlar\n    let accent = Color::hex(0x6D7AF2);\n    let surface = \"Pastel Atelier\";\n    theme.palette.accent = accent;\n    let fps = 120.0;\n}".to_string(),
            code_lang: "rust".to_string(),
            code_line: 6,
            modifiers: Modifiers::default(),
            active_tool: "pencil".to_string(),
            brush_color: Color::hex(0x6D7AF2),
            brush_size: 28.0,
            obj_pos: [12.5, 4.0, -2.5],
            uv_offset: [0.5, 0.25],
            active_layer: "hero".to_string(),
            layers: vec![
                ("hero".into(), "Ana Karakter".into(), true, false, 1.0, Color::hex(0x6D7AF2)),
                ("glow".into(), "Pastel Işık Katmanı".into(), true, false, 0.78, Color::hex(0xDF6EA9)),
                ("grid".into(), "İzometrik Izgara".into(), true, true, 0.45, Color::hex(0x2FA378)),
                ("bg".into(), "Arka Plan Tuval".into(), true, true, 1.0, Color::hex(0xE88246)),
            ],
            playhead: 42.0,
            playing: false,
            log_filter: "all".to_string(),
            logs: vec![
                ("info".into(), "00:14:02".into(), "[render]".into(), "wgpu 120 FPS SDF pipeline hazır (4 batch)".into()),
                ("info".into(), "00:14:05".into(), "[scene]".into(), "Ana Karakter düğümü yüklendi (4 katman)".into()),
                ("warn".into(), "00:14:09".into(), "[shader]".into(), "Pastel ışık örnekleme kalitesi yüksek modda".into()),
                ("debug".into(), "00:14:12".into(), "[spring]".into(), "Yay fiziği 0.004s alt adım çözümü aktif".into()),
                ("error".into(), "00:14:15".into(), "[asset]".into(), "opsiyonel_normal_map.png bulunamadı (fallback)".into()),
            ],
            slider_a: 340.0,
            slider_b: 0.85,
            progress_val: 68.0,
            opt_vsync: true,
            opt_motion: true,
            opt_morph: false,
            opt_glow: true,
            chk_a: true,
            chk_b: true,
            chk_c: false,
            plan: 1,
            acc_open: [true, false],
            form_name: "Tessera Studio".to_string(),
            form_desc: "Kendi Rust UI kütüphanem — .tess v0.1".to_string(),
            form_search: String::new(),
            race_target: 0.0,
            race_springs: [
                Spring::new(0.0, SpringConfig::new(440.0, 30.0, 1.0)), // Snappy
                Spring::new(0.0, SpringConfig::new(190.0, 24.0, 1.0)), // Smooth
                Spring::new(0.0, SpringConfig::new(280.0, 14.0, 1.0)), // Bouncy
                Spring::new(0.0, SpringConfig::new(360.0, 10.0, 1.0)), // Elastic
                Spring::new(0.0, SpringConfig::new(180.0, 26.0, 2.2)), // Heavy
            ],
            next_toast_id: 1,
            toasts: Vec::new(),
            elapsed: 0.0,
            last_fps_push: -1.0,
            fps_smooth: 120.0,
            bindings_dirty: true,
            close_requested: false,
        };
        app.apply_theme_by_id(0, None);
        app.seed_scroll_items();
        app.sync_bindings();
        app
    }

    fn seed_scroll_items(&mut self) {
        let items: Vec<HashMap<String, UiValue>> = (1..=20)
            .map(|i| {
                let mut m = HashMap::new();
                let kind = match i % 4 {
                    0 => "Shader",
                    1 => "Widget",
                    2 => "Motion",
                    _ => "Layout",
                };
                m.insert("title".into(), UiValue::String(format!("Tessera Modülü #{i:02}")));
                m.insert("tag".into(), UiValue::String(kind.into()));
                m
            })
            .collect();
        self.bindings.set_list("app.scroll_items", items);

        let opt = |label: &str, value: &str, icon: &str| {
            let mut m = HashMap::new();
            m.insert("label".into(), UiValue::String(label.into()));
            m.insert("value".into(), UiValue::String(value.into()));
            m.insert("icon".into(), UiValue::String(icon.into()));
            m
        };
        self.bindings.set_list(
            "app.lang_options",
            vec![
                opt("Rust + wgpu", "rust", "zap"),
                opt("Tessera DSL (.tess)", "tess", "sparkles"),
                opt("WGSL Shader", "wgsl", "layers"),
                opt("Pastel Tasarım Sistemi", "design", "palette"),
                opt("Masaüstü Editör", "editor", "file_code"),
            ],
        );

        let mi = |label: &str, value: &str, icon: &str, sc: &str, danger: bool, sep: bool| {
            let mut m = HashMap::new();
            m.insert("label".into(), UiValue::String(label.into()));
            m.insert("value".into(), UiValue::String(value.into()));
            m.insert("icon".into(), UiValue::String(icon.into()));
            m.insert("shortcut".into(), UiValue::String(sc.into()));
            m.insert("danger".into(), UiValue::Bool(danger));
            m.insert("separator".into(), UiValue::Bool(sep));
            m
        };
        self.bindings.set_list(
            "app.ctx_items",
            vec![
                mi("Kopyala", "copy", "copy", "Ctrl+C", false, false),
                mi("Bileşeni İncele", "inspect", "search", "Ctrl+I", false, false),
                mi("Tema Değiştir", "theme", "palette", "Alt+T", false, false),
                mi("", "", "", "", false, true),
                mi("Sıfırla", "reset", "trash", "Del", true, false),
            ],
        );

        let col = |key: &str, label: &str, w: Option<f32>, right: bool| {
            let mut m = HashMap::new();
            m.insert("key".into(), UiValue::String(key.into()));
            m.insert("label".into(), UiValue::String(label.into()));
            if let Some(w) = w {
                m.insert("width".into(), UiValue::Number(w as f64));
            }
            if right {
                m.insert("align".into(), UiValue::String("right".into()));
            }
            m
        };
        self.bindings.set_list(
            "app.table_cols",
            vec![
                col("name", "Dosya Adı", None, false),
                col("kind", "Tür", Some(120.0), false),
                col("size", "Boyut", Some(90.0), true),
                col("lines", "Satır", Some(76.0), true),
            ],
        );

        let cmd = |id: &str, label: &str, cat: &str, icon: &str, sc: &str| {
            let mut m = HashMap::new();
            m.insert("id".into(), UiValue::String(id.into()));
            m.insert("label".into(), UiValue::String(label.into()));
            m.insert("category".into(), UiValue::String(cat.into()));
            m.insert("icon".into(), UiValue::String(icon.into()));
            m.insert("shortcut".into(), UiValue::String(sc.into()));
            m
        };
        self.bindings.set_list(
            "app.cmd_items",
            vec![
                cmd("theme_next", "Sonraki Pastel Temaya Geç", "Tema", "palette", "Alt+T"),
                cmd("page_editor", "Editör & Dosya Gezgini Aç", "Görünüm", "file_code", "Ctrl+4"),
                cmd("open_drawer", "Çalışma Alanı Çekmecesini Aç", "Panel", "sliders", "Ctrl+B"),
                cmd("new_tab", "Yeni Kod Sekmesi Oluştur", "Editör", "plus", "Ctrl+N"),
                cmd("toggle_modal", "Kaydetme Diyaloğunu Göster", "Dosya", "layers", "Ctrl+S"),
                cmd("run_race", "Yay Fiziği Yarışını Başlat", "Animasyon", "zap", "Space"),
            ],
        );

        let tool = |id: &str, ic: &str, tip: &str, sc: &str, sep: bool| {
            let mut m = HashMap::new();
            m.insert("id".into(), UiValue::String(id.into()));
            m.insert("icon".into(), UiValue::String(ic.into()));
            m.insert("tooltip".into(), UiValue::String(tip.into()));
            m.insert("shortcut".into(), UiValue::String(sc.into()));
            m.insert("separator".into(), UiValue::Bool(sep));
            m
        };
        self.bindings.set_list(
            "app.studio_tools",
            vec![
                tool("move", "move", "Taşı", "V", false),
                tool("pencil", "pencil", "Fırça", "B", false),
                tool("eraser", "eraser", "Silgi", "E", false),
                tool("bucket", "bucket", "Boya Kovası", "G", false),
                tool("picker", "picker", "Damlalık", "I", false),
                tool("", "", "", "", true),
                tool("rect", "rect", "Dikdörtgen", "R", false),
                tool("line", "line", "Çizgi", "L", false),
                tool("mirror", "mirror", "Ayna Simetri", "M", false),
                tool("grid", "grid", "Izgara", "H", false),
            ],
        );

        let trk = |name: &str, col: Color, kfs: &str| {
            let mut m = HashMap::new();
            m.insert("name".into(), UiValue::String(name.into()));
            m.insert("color".into(), UiValue::Color(col));
            m.insert("keyframes".into(), UiValue::String(kfs.into()));
            m
        };
        self.bindings.set_list(
            "app.timeline_tracks",
            vec![
                trk("Konum X/Y", Color::hex(0x6D7AF2), "0:circle, 28:diamond, 64:circle, 112:triangle"),
                trk("Ölçek Yay", Color::hex(0xDF6EA9), "12:triangle, 42:circle, 86:square"),
                trk("Pastel Opaklık", Color::hex(0x2FA378), "0:square, 42:diamond, 96:circle, 120:square"),
            ],
        );

        let nav = |id: &str, label: &str, icon: &str, badge: &str| {
            let mut m = HashMap::new();
            m.insert("id".into(), UiValue::String(id.into()));
            m.insert("label".into(), UiValue::String(label.into()));
            m.insert("icon".into(), UiValue::String(icon.into()));
            if !badge.is_empty() {
                m.insert("badge".into(), UiValue::String(badge.into()));
            }
            m
        };
        self.bindings.set_list(
            "app.nav_items",
            vec![
                nav("kinetic", "Kinetik Lab", "zap", ""),
                nav("components", "Bileşenler", "grid", "56"),
                nav("forms", "Boxed List & Form", "sliders", ""),
                nav("surfaces", "Yüzey & Derinlik", "layers", ""),
                nav("anim", "Animasyon Pisti", "sparkles", ""),
                nav("editor", "Kod Editörü", "file_code", ""),
                nav("studio", "Stüdyo & Tuval", "palette", ""),
            ],
        );
    }

    fn push_toast(&mut self, kind: &str, text: impl Into<String>) {
        let id = self.next_toast_id;
        self.next_toast_id = self.next_toast_id.wrapping_add(1);
        self.toasts.push(ToastItem {
            id,
            text: text.into(),
            kind: kind.to_string(),
            created_at: self.elapsed,
            expires_at: self.elapsed + 3.6,
        });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    fn sync_bindings(&mut self) {
        let b = &mut self.bindings;
        b.set_num("app.page", self.page as f64);
        b.set_num("app.theme_id", self.theme_id as f64);
        b.set_color("app.sys_accent", self.sys_appearance.accent);
        b.set_bool("app.pastel_filter", self.pastel_filter);
        b.set_bool("app.reveal_light", self.reveal_light);
        b.set_str("app.mode_label", if self.is_dark_mode { "Koyu" } else { "Açık" });
        let (nav_id, crumb_tail, page_title) = match self.page {
            0 => ("kinetic", "Kinetik Lab", "Mat Pastel Yüzeyler + Tam Kinetik Animasyonlar"),
            1 => ("components", "Bileşenler", "Varsayılan Bileşen Kütüphanesi (Matte Pastel v0.3)"),
            2 => ("forms", "Boxed List & Form", "GNOME Boxed List & Klavye Erişilebilir Formlar"),
            3 => ("surfaces", "Yüzey & Derinlik", "5 Seviyeli Mat Tonal Yüzeyler & Pencere Katmanları"),
            4 => ("anim", "Animasyon Pisti", "5-Yay Fiziği Karşılaştırma Pisti & WGSL Shader"),
            5 => ("editor", "Kod Editörü", "Bölünmüş Çalışma Alanı, Dosya Ağacı & Kod Editörü"),
            _ => ("studio", "Stüdyo & Tuval", "Çizim & Oyun Motoru Stüdyo Araçları"),
        };
        b.set_str("app.active_nav", nav_id);
        b.set_bool("app.nav_collapsed", self.nav_collapsed);
        b.set_str("app.page_crumb", format!("Tessera  /  Matte Pastel  /  {crumb_tail}"));
        b.set_str("app.page_title", page_title);
        b.set_str("app.modal_title", self.modal_title.clone());
        b.set_str("app.modal_body", self.modal_body.clone());
        let (morph_lbl, morph_tone, morph_loading) = match self.morph_state {
            1 => ("Derleniyor...", "primary", true),
            2 => ("Tamamlandı", "ok", false),
            _ => ("Projeyi Derle", "primary", false),
        };
        b.set_str("app.morph_btn_label", morph_lbl);
        b.set_str("app.morph_btn_tone", morph_tone);
        b.set_bool("app.morph_loading", morph_loading);
        b.set_str(
            "app.density_label",
            match self.density_idx {
                0 => "Compact",
                2 => "Spacious",
                _ => "Regular",
            },
        );
        b.set_str(
            "app.sys_accent_hex",
            {
                let c = self.sys_appearance.accent;
                format!(
                    "#{:02X}{:02X}{:02X} · {}",
                    (c.r * 255.0).round() as u8,
                    (c.g * 255.0).round() as u8,
                    (c.b * 255.0).round() as u8,
                    if self.sys_appearance.is_dark { "Koyu" } else { "Açık" }
                )
            },
        );
        b.set_bool("app.kit_acc_open", self.kit_acc_open);
        b.set_bool("app.kit_toast_open", self.kit_toast_open);
        b.set_str("app.kit_toast_msg", self.kit_toast_msg.clone());
        b.set_str("app.kit_toast_action", self.kit_toast_action.clone());
        b.set_num(
            "app.kit_toast_progress",
            (self.kit_toast_timer / self.kit_toast_duration.max(0.1)).clamp(0.0, 1.0) as f64,
        );
        b.set_num("app.shader_light", if b.theme().is_dark { 0.0 } else { 1.0 });
        b.set_str("app.tab_motion", if self.tab_underline { "underline" } else { "pill" });
        b.set_str(
            "app.tab_motion_btn",
            if self.tab_underline { "Sekme: Çizgi" } else { "Sekme: Pill" },
        );
        b.set_num("app.win_corner_mode", self.win_corner_mode as f64);
        b.set_num("app.win_border_w", self.win_border_w as f64);
        let corners = match self.win_corner_mode {
            0 => WindowCorners::Round,
            1 => WindowCorners::RoundSmall,
            _ => WindowCorners::Square,
        };
        let win_r = corners.logical_radius(self.is_maximized);
        b.set_num("app.win_radius", win_r as f64);
        b.set_num("app.workspace_h", self.workspace_h as f64);
        b.set_num("app.toast_pos", self.toast_pos as f64);
        let (toast_anchor, toast_off) = match self.toast_pos {
            1 => ("top_right", (-20.0, 20.0)),
            2 => ("bottom_center", (0.0, -20.0)),
            _ => ("bottom_right", (-20.0, -20.0)),
        };
        b.set_str("app.toast_anchor", toast_anchor);
        b.set(
            "app.toast_offset",
            UiValue::Tuple(vec![
                UiValue::Number(toast_off.0),
                UiValue::Number(toast_off.1),
            ]),
        );
        b.set_bool("app.modal_open", self.modal_open);
        b.set_bool("app.drawer_open", self.drawer_open);
        b.set_bool("app.popover_open", self.popover_open);
        b.set_bool("app.ctx_open", self.ctx_open);
        b.set(
            "app.ctx_pos",
            UiValue::Tuple(vec![
                UiValue::Number(self.ctx_pos.0 as f64),
                UiValue::Number(self.ctx_pos.1 as f64),
            ]),
        );
        b.set_bool("app.callout_visible", self.callout_visible);
        b.set_str("app.select_lang", self.select_lang.clone());
        b.set_bool("app.select_open_preview", self.select_open_preview);
        b.set_num("app.stepper_cols", self.stepper_cols as f64);
        b.set_num("app.stepper_radius", self.stepper_radius as f64);
        b.set_bool("app.chip0", self.chip_selected[0]);
        b.set_bool("app.chip1", self.chip_selected[1]);
        b.set_bool("app.chip2", self.chip_selected[2]);
        b.set_str("app.form_notes", self.form_notes.clone());

        // Stage 3 bindings
        b.set_bool("app.cmd_open", self.cmd_open);
        b.set_num("app.split_sidebar", self.split_sidebar as f64);
        b.set_num("app.split_editor_v", self.split_editor_v as f64);
        b.set_str("app.selected_file", self.selected_file.clone());
        b.set_str("app.active_tab", self.active_tab.clone());
        b.set_str("app.sort_col", self.sort_col.clone());
        b.set_bool("app.sort_asc", self.sort_asc);
        b.set_str("app.code_content", self.code_content.clone());
        b.set_str("app.code_lang", self.code_lang.clone());
        b.set_num("app.code_line", self.code_line as f64);
        b.set_str(
            "app.editor_pos",
            format!("Satır {}  ·  UTF-8  ·  {}", self.code_line + 1, self.code_lang.to_uppercase()),
        );

        // Tree items
        let mut tree = Vec::new();
        let add_tree = |v: &mut Vec<HashMap<String, UiValue>>, id: &str, lbl: &str, d: usize, dir: bool, exp: bool, badge: &str| {
            let mut m = HashMap::new();
            m.insert("id".into(), UiValue::String(id.into()));
            m.insert("label".into(), UiValue::String(lbl.into()));
            m.insert("depth".into(), UiValue::Number(d as f64));
            m.insert("is_dir".into(), UiValue::Bool(dir));
            m.insert("expanded".into(), UiValue::Bool(exp));
            if !badge.is_empty() {
                m.insert("badge".into(), UiValue::String(badge.into()));
            }
            v.push(m);
        };
        add_tree(&mut tree, "crates", "crates", 0, true, self.tree_expanded[0], "8");
        if self.tree_expanded[0] {
            add_tree(&mut tree, "tessera-ui", "tessera-ui", 1, true, self.tree_expanded[1], "");
            if self.tree_expanded[1] {
                add_tree(&mut tree, "runtime.rs", "runtime.rs", 2, false, false, "M");
                add_tree(&mut tree, "widgets_editor.rs", "widgets_editor.rs", 2, false, false, "A");
                add_tree(&mut tree, "loader.rs", "loader.rs", 2, false, false, "");
            }
            add_tree(&mut tree, "tessera-theme", "tessera-theme", 1, true, self.tree_expanded[2], "");
            if self.tree_expanded[2] {
                add_tree(&mut tree, "theme.rs", "lib.rs", 2, false, false, "");
            }
        }
        add_tree(&mut tree, "showcase.tess", "showcase.tess", 0, false, false, "DSL");
        add_tree(&mut tree, "Cargo.toml", "Cargo.toml", 0, false, false, "");
        b.set_list("app.tree_items", tree);

        // Breadcrumbs
        let crumb = |lbl: &str, val: &str, ic: &str| {
            let mut m = HashMap::new();
            m.insert("label".into(), UiValue::String(lbl.into()));
            m.insert("value".into(), UiValue::String(val.into()));
            if !ic.is_empty() {
                m.insert("icon".into(), UiValue::String(ic.into()));
            }
            m
        };
        b.set_list(
            "app.crumbs",
            vec![
                crumb("tessera", "root", "folder"),
                crumb("crates", "crates", ""),
                crumb("tessera-ui", "tessera-ui", ""),
                crumb(&self.selected_file, &self.selected_file, "file_code"),
            ],
        );

        // Tabs
        let tabs: Vec<HashMap<String, UiValue>> = self
            .open_tabs
            .iter()
            .map(|(id, lbl, dirty)| {
                let mut m = HashMap::new();
                m.insert("id".into(), UiValue::String(id.clone()));
                m.insert("label".into(), UiValue::String(lbl.clone()));
                m.insert("icon".into(), UiValue::String("file_code".into()));
                m.insert("dirty".into(), UiValue::Bool(*dirty));
                m.insert("closable".into(), UiValue::Bool(true));
                m
            })
            .collect();
        b.set_list("app.open_tabs", tabs);

        // Sortable multi-select file table rows
        let mut raw_rows = vec![
            ("runtime.rs", "Rust Kaynak", "118 KB", 3280i32),
            ("widgets_editor.rs", "Editör Modülü", "24 KB", 640),
            ("widgets_ext.rs", "UI Bileşenleri", "19 KB", 510),
            ("showcase.tess", "Tessera DSL", "22 KB", 590),
            ("theme.rs", "Pastel Tema", "15 KB", 412),
        ];
        raw_rows.sort_by(|a, b| {
            let ord = match self.sort_col.as_str() {
                "kind" => a.1.cmp(b.1),
                "size" | "lines" => a.3.cmp(&b.3),
                _ => a.0.cmp(b.0),
            };
            if self.sort_asc { ord } else { ord.reverse() }
        });
        let rows: Vec<HashMap<String, UiValue>> = raw_rows
            .into_iter()
            .map(|(name, kind, sz, lines)| {
                let mut m = HashMap::new();
                m.insert("id".into(), UiValue::String(name.into()));
                m.insert("name".into(), UiValue::String(name.into()));
                m.insert("kind".into(), UiValue::String(kind.into()));
                m.insert("size".into(), UiValue::String(sz.into()));
                m.insert("lines".into(), UiValue::String(lines.to_string()));
                m.insert("icon".into(), UiValue::String("file_code".into()));
                m.insert(
                    "selected".into(),
                    UiValue::Bool(self.selected_rows.iter().any(|r| r == name)),
                );
                m
            })
            .collect();
        b.set_list("app.table_rows", rows);

        // Stage 4 Studio & Game Engine bindings
        b.set_str("app.active_tool", self.active_tool.clone());
        b.set_color("app.brush_color", self.brush_color);
        b.set_num("app.brush_size", self.brush_size as f64);
        b.set(
            "app.obj_pos",
            UiValue::Tuple(vec![
                UiValue::Number(self.obj_pos[0] as f64),
                UiValue::Number(self.obj_pos[1] as f64),
                UiValue::Number(self.obj_pos[2] as f64),
            ]),
        );
        b.set(
            "app.uv_offset",
            UiValue::Tuple(vec![
                UiValue::Number(self.uv_offset[0] as f64),
                UiValue::Number(self.uv_offset[1] as f64),
            ]),
        );
        b.set_str("app.active_layer", self.active_layer.clone());
        let layer_list: Vec<HashMap<String, UiValue>> = self
            .layers
            .iter()
            .map(|(id, name, vis, lock, op, col)| {
                let mut m = HashMap::new();
                m.insert("id".into(), UiValue::String(id.clone()));
                m.insert("name".into(), UiValue::String(name.clone()));
                m.insert("visible".into(), UiValue::Bool(*vis));
                m.insert("locked".into(), UiValue::Bool(*lock));
                m.insert("opacity".into(), UiValue::Number(*op as f64));
                m.insert("color".into(), UiValue::Color(*col));
                m
            })
            .collect();
        b.set_list("app.layers", layer_list);
        b.set_num("app.playhead", self.playhead as f64);
        b.set_bool("app.playing", self.playing);
        b.set_str("app.log_filter", self.log_filter.clone());
        let log_list: Vec<HashMap<String, UiValue>> = self
            .logs
            .iter()
            .map(|(lvl, t, src, msg)| {
                let mut m = HashMap::new();
                m.insert("level".into(), UiValue::String(lvl.clone()));
                m.insert("time".into(), UiValue::String(t.clone()));
                m.insert("source".into(), UiValue::String(src.clone()));
                m.insert("message".into(), UiValue::String(msg.clone()));
                m
            })
            .collect();
        b.set_list("app.logs", log_list);

        b.set_num("app.slider_a", self.slider_a as f64);
        b.set_str("app.slider_a_lbl", format!("{} N/m", self.slider_a.round() as i32));
        b.set_num("app.slider_b", self.slider_b as f64);
        b.set_num("app.progress_val", self.progress_val as f64);
        b.set_bool("app.opt_vsync", self.opt_vsync);
        b.set_bool("app.opt_motion", self.opt_motion);
        b.set_bool("app.opt_morph", self.opt_morph);
        b.set_bool("app.opt_glow", self.opt_glow);
        b.set_bool("app.chk_a", self.chk_a);
        b.set_bool("app.chk_b", self.chk_b);
        b.set_bool("app.chk_c", self.chk_c);
        b.set_num("app.plan", self.plan as f64);

        b.set_bool("app.acc0_open", self.acc_open[0]);
        b.set_bool("app.acc1_open", self.acc_open[1]);
        b.set_str("app.acc0_icon", if self.acc_open[0] { "chevron_up" } else { "chevron_down" });
        b.set_str("app.acc1_icon", if self.acc_open[1] { "chevron_up" } else { "chevron_down" });

        b.set_str("app.form_name", self.form_name.clone());
        b.set_str("app.form_desc", self.form_desc.clone());
        b.set_str("app.form_search", self.form_search.clone());
        b.set_str(
            "app.preview_title",
            if self.form_name.is_empty() {
                "(Başlıksız Proje)".to_string()
            } else {
                self.form_name.clone()
            },
        );
        b.set_str(
            "app.preview_desc",
            if self.form_desc.is_empty() {
                "Açıklama girmek için soldaki kutuya tıkla ve yaz.".to_string()
            } else {
                self.form_desc.clone()
            },
        );
        b.set_str(
            "app.preview_search",
            if self.form_search.is_empty() {
                "Filtre: Tümü".to_string()
            } else {
                format!("Ara: {}", self.form_search)
            },
        );

        let theme_name = match self.theme_id {
            0 if self.pastel_filter => "Sistem (Pastel)",
            0 => "Sistem (Ham)",
            1 => "Porcelain",
            2 => "Sage Paper",
            3 => "Warm Clay",
            4 => "Dusty Rose",
            _ => "Velvet Dusk",
        };
        b.set_str("app.theme_label", theme_name);
        b.set_str("app.fps_label", format!("{:.0} FPS · GPU", self.fps_smooth));

        let primary = b.get("theme.primary").and_then(UiValue::as_color).unwrap_or(Color::hex(0xB4BEFE));
        let ok = b.get("theme.ok").and_then(UiValue::as_color).unwrap_or(Color::hex(0xA6E3A1));
        let peach = b.get("theme.accent_peach").and_then(UiValue::as_color).unwrap_or(Color::hex(0xFAB387));
        let danger = b.get("theme.danger").and_then(UiValue::as_color).unwrap_or(Color::hex(0xF38BA8));

        let toast_list: Vec<HashMap<String, UiValue>> = self
            .toasts
            .iter()
            .map(|t| {
                let mut m = HashMap::new();
                let col = match t.kind.as_str() {
                    "ok" => ok,
                    "warn" => peach,
                    "danger" => danger,
                    _ => primary,
                };
                let dur = (t.expires_at - t.created_at).max(0.1);
                let rem = ((t.expires_at - self.elapsed) / dur).clamp(0.0, 1.0);
                m.insert("id".into(), UiValue::Number(t.id as f64));
                m.insert("text".into(), UiValue::String(t.text.clone()));
                m.insert("color".into(), UiValue::Color(col));
                m.insert("tint".into(), UiValue::Color(col.with_alpha(0.20)));
                m.insert("progress".into(), UiValue::Number(rem as f64));
                m
            })
            .collect();
        b.set_list("app.toasts", toast_list);
    }

    fn handle_action(&mut self, act: ActionEvent, window: &WindowController) {
        self.bindings_dirty = true;
        match act.name.as_str() {
            "app.win_minimize" => window.minimize(),
            "app.win_maximize" => window.toggle_maximize(),
            "app.win_close" => self.close_requested = true,
            "app.set_page" => {
                if let Some(p) = act.arg_usize(0) {
                    self.page = p.min(6);
                }
            }
            "app.select_nav" => {
                if let Some(id) = act.arg_str(0) {
                    self.page = match id {
                        "kinetic" => 0,
                        "components" => 1,
                        "forms" => 2,
                        "surfaces" => 3,
                        "anim" => 4,
                        "editor" => 5,
                        "studio" => 6,
                        _ => 0,
                    };
                }
            }
            "app.toggle_nav_rail" => {
                if let Some(c) = act.arg_bool(0) {
                    self.nav_collapsed = c;
                } else {
                    self.nav_collapsed = !self.nav_collapsed;
                }
            }
            "app.toggle_dark_mode" => {
                self.is_dark_mode = !self.is_dark_mode;
                self.queue_radial_transition();
                self.apply_theme_by_id(self.theme_id, Some(window));
            }
            "app.run_morph_build" => {
                if self.morph_state == 0 {
                    self.morph_state = 1;
                    self.morph_timer = 1.05;
                }
            }
            "app.open_hero_detail" => {
                let idx = act.arg_usize(0).unwrap_or(0);
                let (t, b) = match idx {
                    0 => (
                        "Matte Frosted Layer",
                        "Yalnızca yüzen katmanlarda (sidebar, popover, menü, HUD) kullanılan sakin mat yüzeyler — sıfır neon, odak dışı pencerede otomatik opak fallback.",
                    ),
                    1 => (
                        "Spring Physics Engine",
                        "tessera-anim yarı-örtük Euler alt-adımlamalı yay motoru: hedef orta yolda değişse bile mevcut hız (velocity) korunur.",
                    ),
                    _ => (
                        "M3 Expressive Shape Morph",
                        "Bileşenler basılma ve seçilme anında köşe yarıçapını ve durumunu organik olarak dönüştürür; sistem rengi OKLCH ile mat pastele dengelenir.",
                    ),
                };
                self.modal_title = t.to_string();
                self.modal_body = b.to_string();
                self.modal_open = true;
            }
            "app.set_theme" => {
                if let Some(id) = act.arg_usize(0) {
                    if id == 5 {
                        self.is_dark_mode = true;
                    }
                    self.queue_radial_transition();
                    self.apply_theme_by_id(id, Some(window));
                }
            }
            "app.set_pastel_filter" => {
                if let Some(v) = act.arg_bool(0) {
                    self.pastel_filter = v;
                    self.queue_radial_transition();
                    self.apply_theme_by_id(0, Some(window));
                    self.kit_toast_msg = if v {
                        "OKLCH Mat Pastel filtresi açıldı".into()
                    } else {
                        "Ham sistem vurgu rengi etkin".into()
                    };
                    self.kit_toast_action.clear();
                    self.kit_toast_open = true;
                    self.kit_toast_timer = 3.2;
                    self.kit_toast_duration = 3.2;
                }
            }
            "app.set_reveal_light" => {
                if let Some(v) = act.arg_bool(0) {
                    self.reveal_light = v;
                    self.apply_theme_by_id(self.theme_id, Some(window));
                    self.kit_toast_msg = if v {
                        "Opt-in imleç ışığı (reveal_light) açıldı".into()
                    } else {
                        "İmleç ışığı kapatıldı (mat yüzey)".into()
                    };
                    self.kit_toast_action.clear();
                    self.kit_toast_open = true;
                    self.kit_toast_timer = 3.2;
                    self.kit_toast_duration = 3.2;
                }
            }
            "app.cycle_density" => {
                self.density_idx = (self.density_idx + 1) % 3;
                self.apply_theme_by_id(self.theme_id, Some(window));
                let name = match self.density_idx {
                    0 => "Compact (IDE)",
                    2 => "Spacious",
                    _ => "Regular",
                };
                self.kit_toast_msg = format!("Yoğunluk: {name}");
                self.kit_toast_action.clear();
                self.kit_toast_open = true;
                self.kit_toast_timer = 3.0;
                self.kit_toast_duration = 3.0;
            }
            "app.toggle_kit_acc" => {
                if let Some(v) = act.arg_bool(0) {
                    self.kit_acc_open = v;
                } else {
                    self.kit_acc_open = !self.kit_acc_open;
                }
            }
            "app.trigger_kit_toast" => {
                let msg = act.arg_str(0).unwrap_or("Kayıt arşivlendi").to_string();
                self.kit_toast_msg = msg;
                self.kit_toast_action = "Geri Al".into();
                self.kit_toast_open = true;
                self.kit_toast_timer = 4.5;
                self.kit_toast_duration = 4.5;
            }
            "app.undo_kit_toast" => {
                self.kit_toast_open = false;
                self.kit_toast_timer = 0.0;
                self.kit_toast_msg = "İşlem geri alındı".into();
                self.kit_toast_action.clear();
                self.kit_toast_open = true;
                self.kit_toast_timer = 2.4;
                self.kit_toast_duration = 2.4;
            }
            "app.close_kit_toast" => {
                self.kit_toast_open = false;
                self.kit_toast_timer = 0.0;
            }
            "app.set_slider_a" => {
                if let Some(v) = act.arg_f32(0) {
                    self.slider_a = v;
                    self.progress_val = v;
                }
            }
            "app.set_slider_b" => {
                if let Some(v) = act.arg_f32(0) {
                    self.slider_b = v;
                }
            }
            "app.bump_progress" => {
                if let Some(d) = act.arg_f32(0) {
                    self.progress_val = (self.progress_val + d).clamp(0.0, 100.0);
                    self.slider_a = self.progress_val;
                }
            }
            "app.reset_progress" => {
                self.progress_val = 0.0;
                self.slider_a = 0.0;
            }
            "app.set_opt_vsync" => {
                if let Some(v) = act.arg_bool(0) {
                    self.opt_vsync = v;
                }
            }
            "app.set_opt_motion" => {
                if let Some(v) = act.arg_bool(0) {
                    self.opt_motion = v;
                }
            }
            "app.set_opt_morph" => {
                if let Some(v) = act.arg_bool(0) {
                    self.opt_morph = v;
                }
            }
            "app.set_opt_glow" => {
                if let Some(v) = act.arg_bool(0) {
                    self.opt_glow = v;
                }
            }
            "app.toggle_tab_motion" => {
                self.tab_underline = !self.tab_underline;
                self.push_toast(
                    "info",
                    if self.tab_underline {
                        "Üst sekmeler: Kayan alt çizgi (Underline)"
                    } else {
                        "Üst sekmeler: Kayan kapsül (Pill)"
                    },
                );
            }
            "app.set_chk_a" => {
                if let Some(v) = act.arg_bool(0) {
                    self.chk_a = v;
                }
            }
            "app.set_chk_b" => {
                if let Some(v) = act.arg_bool(0) {
                    self.chk_b = v;
                }
            }
            "app.set_chk_c" => {
                if let Some(v) = act.arg_bool(0) {
                    self.chk_c = v;
                }
            }
            "app.set_plan" => {
                if let Some(p) = act.arg_usize(0) {
                    self.plan = p;
                }
            }
            "app.trigger_race" => {
                self.race_target = if self.race_target < 0.5 { 1.0 } else { 0.0 };
                for s in &mut self.race_springs {
                    s.set_target(self.race_target);
                }
            }
            "app.toggle_acc" => {
                if let Some(i) = act.arg_usize(0) {
                    if i < 2 {
                        self.acc_open[i] = !self.acc_open[i];
                    }
                }
            }
            "app.set_form_name" => {
                if let Some(s) = act.arg_str(0) {
                    self.form_name = s.to_string();
                }
            }
            "app.set_form_desc" => {
                if let Some(s) = act.arg_str(0) {
                    self.form_desc = s.to_string();
                }
            }
            "app.set_form_search" => {
                if let Some(s) = act.arg_str(0) {
                    self.form_search = s.to_string();
                }
            }
            "app.submit_form" => {
                let msg = format!("Kaydedildi: {}", self.form_name);
                self.push_toast("ok", msg);
            }
            "app.clear_form" => {
                self.form_name.clear();
                self.form_desc.clear();
                self.form_search.clear();
                self.push_toast("warn", "Form alanları temizlendi.");
            }
            "app.set_corners" => {
                if let Some(c) = act.arg_usize(0) {
                    self.win_corner_mode = c.min(2);
                    let wc = match self.win_corner_mode {
                        0 => WindowCorners::Round,
                        1 => WindowCorners::RoundSmall,
                        _ => WindowCorners::Square,
                    };
                    window.set_corners(wc);
                }
            }
            "app.set_border_w" => {
                if let Some(w) = act.arg_f32(0) {
                    self.win_border_w = w;
                }
            }
            "app.set_toast_pos" => {
                if let Some(p) = act.arg_usize(0) {
                    self.toast_pos = p.min(2);
                    let lbl = match self.toast_pos {
                        1 => "Bildirim konumu: Sağ Üst",
                        2 => "Bildirim konumu: Alt Orta",
                        _ => "Bildirim konumu: Sağ Alt (Varsayılan)",
                    };
                    self.push_toast("info", lbl);
                }
            }
            "app.open_modal" => {
                self.modal_title = "Değişiklikleri kaydet?".to_string();
                self.modal_body = "Kapatmadan önce proje ayarlarını kaydetmek ister misin? Kaydedilmeyen düzenlemeler geri alınamaz.".to_string();
                self.modal_open = true;
            }
            "app.close_modal" => self.modal_open = false,
            "app.confirm_modal" => {
                self.modal_open = false;
                self.push_toast("ok", "Modal işlemi onaylandı!");
            }
            "app.open_drawer" => self.drawer_open = true,
            "app.close_drawer" => self.drawer_open = false,
            "app.toggle_popover" => self.popover_open = !self.popover_open,
            "app.close_popover" => self.popover_open = false,
            "app.open_ctx" => {
                if let Some(UiValue::Tuple(t)) = act.args.first() {
                    if let (Some(x), Some(y)) = (
                        t.first().and_then(UiValue::as_f32),
                        t.get(1).and_then(UiValue::as_f32),
                    ) {
                        self.ctx_pos = (x, y);
                    }
                }
                self.ctx_open = true;
            }
            "app.close_ctx" => self.ctx_open = false,
            "app.on_ctx_select" => {
                let val = act.arg_str(0).unwrap_or("").to_string();
                self.ctx_open = false;
                if val == "theme" {
                    let next = (self.theme_id + 1) % 6;
                    self.queue_radial_transition();
                    self.apply_theme_by_id(next, Some(window));
                }
                self.push_toast("info", format!("Bağlam menüsü: {val}"));
            }
            "app.dismiss_callout" => {
                self.callout_visible = false;
                self.push_toast("info", "Uyarı kartı gizlendi.");
            }
            "app.set_lang" => {
                if let Some(s) = act.arg_str(0) {
                    self.select_lang = s.to_string();
                    self.select_open_preview = false;
                    self.push_toast("ok", format!("Seçildi: {s}"));
                }
            }
            "app.set_stepper_cols" => {
                if let Some(v) = act.arg_f32(0) {
                    self.stepper_cols = v;
                }
            }
            "app.set_stepper_radius" => {
                if let Some(v) = act.arg_f32(0) {
                    self.stepper_radius = v;
                }
            }
            "app.toggle_chip" => {
                if let Some(i) = act.arg_usize(0) {
                    if i < 3 {
                        self.chip_selected[i] = !self.chip_selected[i];
                    }
                }
            }
            "app.set_form_notes" => {
                if let Some(s) = act.arg_str(0) {
                    self.form_notes = s.to_string();
                }
            }
            "app.open_cmd" => self.cmd_open = true,
            "app.close_cmd" => self.cmd_open = false,
            "app.run_cmd" => {
                let id = act.arg_str(0).unwrap_or("").to_string();
                self.cmd_open = false;
                match id.as_str() {
                    "theme_next" => {
                        let next = (self.theme_id + 1) % 6;
                        self.queue_radial_transition();
                        self.apply_theme_by_id(next, Some(window));
                    }
                    "page_editor" => self.page = 4,
                    "open_drawer" => self.drawer_open = true,
                    "new_tab" => {
                        let idx = self.open_tabs.len() + 1;
                        let name = format!("yeni_{idx}.tess");
                        self.open_tabs.push((name.clone(), name.clone(), true));
                        self.active_tab = name;
                    }
                    "toggle_modal" => self.modal_open = true,
                    "run_race" => {
                        self.page = 1;
                        self.race_target = if self.race_target < 0.5 { 1.0 } else { 0.0 };
                        for s in &mut self.race_springs {
                            s.set_target(self.race_target);
                        }
                    }
                    _ => {}
                }
                self.push_toast("ok", format!("Komut çalıştırıldı: {id}"));
            }
            "app.set_split_sidebar" => {
                if let Some(r) = act.arg_f32(0) {
                    self.split_sidebar = r;
                }
            }
            "app.set_split_editor_v" => {
                if let Some(r) = act.arg_f32(0) {
                    self.split_editor_v = r;
                }
            }
            "app.toggle_tree" => {
                if let Some(id) = act.arg_str(0) {
                    match id {
                        "crates" => self.tree_expanded[0] = !self.tree_expanded[0],
                        "tessera-ui" => self.tree_expanded[1] = !self.tree_expanded[1],
                        "tessera-theme" => self.tree_expanded[2] = !self.tree_expanded[2],
                        _ => {}
                    }
                }
            }
            "app.select_file" => {
                if let Some(id) = act.arg_str(0) {
                    self.select_editor_file(id);
                }
            }
            "app.close_tab" => {
                if let Some(id) = act.arg_str(0) {
                    self.open_tabs.retain(|(tid, _, _)| tid != id);
                    if self.active_tab == id {
                        if let Some((first, _, _)) = self.open_tabs.first() {
                            self.active_tab = first.clone();
                        }
                    }
                }
            }
            "app.add_tab" => {
                let n = self.open_tabs.len() + 1;
                let id = format!("mod_{n}.tess");
                self.open_tabs.push((id.clone(), id.clone(), true));
                self.select_editor_file(&id);
            }
            "app.sort_table" => {
                if let Some(col) = act.arg_str(0) {
                    if self.sort_col == col {
                        self.sort_asc = !self.sort_asc;
                    } else {
                        self.sort_col = col.to_string();
                        self.sort_asc = true;
                    }
                }
            }
            "app.select_table_row" => {
                if let Some(row_id) = act.arg_str(0) {
                    if let Some(pos) = self.selected_rows.iter().position(|r| r == row_id) {
                        self.selected_rows.remove(pos);
                    } else {
                        self.selected_rows.push(row_id.to_string());
                    }
                }
            }
            "app.set_code" => {
                if let Some(s) = act.arg_str(0) {
                    self.code_content = s.to_string();
                }
            }
            "app.set_tool" => {
                if let Some(t) = act.arg_str(0) {
                    self.active_tool = t.to_string();
                    self.logs.push((
                        "info".into(),
                        "00:14:18".into(),
                        "[tool]".into(),
                        format!("Araç seçildi: {t}"),
                    ));
                }
            }
            "app.set_brush_color" => {
                if let Some(c) = act.args.first().and_then(UiValue::as_color) {
                    self.brush_color = c;
                }
            }
            "app.set_brush_size" => {
                if let Some(v) = act.arg_f32(0) {
                    self.brush_size = v;
                }
            }
            "app.set_obj_pos" => {
                if let Some(UiValue::Tuple(t)) = act.args.first() {
                    if let (Some(x), Some(y), Some(z)) = (
                        t.first().and_then(UiValue::as_f32),
                        t.get(1).and_then(UiValue::as_f32),
                        t.get(2).and_then(UiValue::as_f32),
                    ) {
                        self.obj_pos = [x, y, z];
                    }
                }
            }
            "app.set_uv_offset" => {
                if let Some(UiValue::Tuple(t)) = act.args.first() {
                    if let (Some(x), Some(y)) = (
                        t.first().and_then(UiValue::as_f32),
                        t.get(1).and_then(UiValue::as_f32),
                    ) {
                        self.uv_offset = [x, y];
                    }
                }
            }
            "app.select_layer" => {
                if let Some(id) = act.arg_str(0) {
                    self.active_layer = id.to_string();
                }
            }
            "app.toggle_layer" => {
                if let Some(UiValue::Tuple(t)) = act.args.first() {
                    let id = t.first().and_then(UiValue::as_str).unwrap_or("");
                    let op = t.get(1).and_then(UiValue::as_str).unwrap_or("");
                    if let Some(idx) = self.layers.iter().position(|l| l.0 == id) {
                        match op {
                            "visible" => self.layers[idx].2 = !self.layers[idx].2,
                            "locked" => self.layers[idx].3 = !self.layers[idx].3,
                            "up" if idx > 0 => self.layers.swap(idx, idx - 1),
                            "down" if idx + 1 < self.layers.len() => self.layers.swap(idx, idx + 1),
                            _ => {}
                        }
                    }
                }
            }
            "app.set_playhead" => {
                if let Some(f) = act.arg_f32(0) {
                    self.playhead = f.clamp(0.0, 120.0);
                }
            }
            "app.toggle_play" => {
                self.playing = !self.playing;
            }
            "app.set_log_filter" => {
                if let Some(f) = act.arg_str(0) {
                    self.log_filter = f.to_string();
                }
            }
            "app.clear_logs" => {
                self.logs.clear();
            }
            "app.toast" => {
                let msg = act.arg_str(1).unwrap_or("Bildirim").to_string();
                self.kit_toast_msg = msg;
                self.kit_toast_action.clear();
                self.kit_toast_open = true;
                self.kit_toast_timer = 3.6;
                self.kit_toast_duration = 3.6;
            }
            _ => {}
        }
    }
    fn select_editor_file(&mut self, id: &str) {
        if matches!(id, "crates" | "tessera-ui" | "tessera-theme") {
            return;
        }
        self.selected_file = id.to_string();
        self.active_tab = id.to_string();
        if !self.open_tabs.iter().any(|(tid, _, _)| tid == id) {
            self.open_tabs.push((id.to_string(), id.to_string(), false));
        }
        if id.ends_with(".tess") {
            self.code_lang = "tess".to_string();
            self.code_content = "// Declarative .tess bileşen örneği\nwindow(\"Pastel IDE\") {\n    bg: theme.void\n    split_pane {\n        direction: \"horizontal\"\n        ratio: 0.25\n        tree_view(app.selected_file) { items: app.tree_items }\n        code_view(app.code) { language: \"tess\", editable: true }\n    }\n}".to_string();
        } else {
            self.code_lang = "rust".to_string();
            self.code_content = "// Tessera UI — Fine-Grained Reactive Spring Engine\npub struct SpringConfig {\n    pub stiffness: f32,\n    pub damping: f32,\n}\n\npub fn apply_pastel_theme(theme: &mut Theme) {\n    // Parlak pastel tasarım kimliği: ferah yüzeyler & ince konturlar\n    let accent = Color::hex(0x6D7AF2);\n    let surface = \"Pastel Atelier\";\n    theme.palette.accent = accent;\n    let fps = 120.0;\n}".to_string();
        }
    }

    fn queue_radial_transition(&mut self) {
        if !self.bindings.theme().reduced_motion {
            self.pending_radial_origin = Some(self.last_pointer_pos);
        }
    }

    fn apply_theme_by_id(&mut self, id: usize, window: Option<&WindowController>) {
        self.theme_id = id.min(5);
        let density = match self.density_idx {
            0 => Density::Compact,
            2 => Density::Spacious,
            _ => Density::Regular,
        };
        let dark = self.is_dark_mode;
        let mut next = match self.theme_id {
            0 => Theme::from_system_color(
                self.sys_appearance.accent,
                dark,
                self.pastel_filter,
            ),
            1 => if dark { Theme::pastel_lavender() } else { Theme::pastel_atelier() },
            2 => if dark {
                Theme::from_system_color(Color::hex(0x3B8A76), true, true)
            } else {
                Theme::pastel_matcha()
            },
            3 => if dark { Theme::pastel_clay_dark() } else { Theme::pastel_clay() },
            4 => if dark { Theme::pastel_rose() } else { Theme::pastel_blossom() },
            _ => Theme::pastel_lavender(),
        };
        next.density = density;
        next.reveal_light_default = self.reveal_light;
        let is_dark = next.is_dark;
        self.bindings.apply_theme(next);
        if let Some(w) = window {
            w.set_dark_mode(is_dark);
        }
    }

    fn render_ui(&self, painter: &mut Painter<'_>) {
        let primary = self.bindings.get("theme.primary").and_then(UiValue::as_color).unwrap_or(Color::hex(0x6D7AF2));
        let accent = self.bindings.get("theme.accent").and_then(UiValue::as_color).unwrap_or(Color::hex(0xDF6EA9));
        let mint = self.bindings.get("theme.accent_mint").and_then(UiValue::as_color).unwrap_or(Color::hex(0x2FA378));
        let peach = self.bindings.get("theme.accent_peach").and_then(UiValue::as_color).unwrap_or(Color::hex(0xE88246));
        let sky = self.bindings.get("theme.accent_sky").and_then(UiValue::as_color).unwrap_or(Color::hex(0x2C9AD4));
        let text_soft = self.bindings.get("theme.text_soft").and_then(UiValue::as_color).unwrap_or(Color::hex(0x525A78));
        let border = self.bindings.get("theme.border").and_then(UiValue::as_color).unwrap_or(Color::hexa(0x2E34541C));

        let labels = [
            ("Snappy  (k=440, d=30)", primary),
            ("Smooth  (k=190, d=24)", sky),
            ("Bouncy  (k=280, d=14)", mint),
            ("Elastic (k=360, d=10)", accent),
            ("Heavy   (k=180, m=2.2)", peach),
        ];

        self.ui.render(painter, &self.shaders, |slot, vp, p| {
            if slot == "studio_canvas" {
                let is_dark = self.bindings.theme().is_dark;
                let bg = if is_dark {
                    Color::hex(0x161824)
                } else {
                    Color::hex(0xF6F6FC)
                };
                let inner_vp = vp.inset(1.0);
                p.fill_rounded(inner_vp, 12.0, bg);
                let grid_col = if is_dark {
                    Color::hexa(0xCAD3F514)
                } else {
                    Color::hexa(0x2B325216)
                };
                let step = 28.0;
                let mut gx = inner_vp.x + step;
                while gx < inner_vp.right() {
                    p.line(Point::new(gx, inner_vp.y + 4.0), Point::new(gx, inner_vp.bottom() - 4.0), 1.0, grid_col);
                    gx += step;
                }
                let mut gy = inner_vp.y + step;
                while gy < inner_vp.bottom() {
                    p.line(Point::new(inner_vp.x + 4.0, gy), Point::new(inner_vp.right() - 4.0, gy), 1.0, grid_col);
                    gy += step;
                }
                let phase = (self.playhead / 120.0) * std::f32::consts::TAU;
                let cx = vp.center().x + self.obj_pos[0] * 1.4 + phase.sin() * 14.0;
                let cy = vp.center().y - self.obj_pos[1] * 1.4 + phase.cos() * 8.0;
                let base_r = (36.0 + self.brush_size * 0.65).clamp(28.0, 96.0);

                p.fill_rounded(
                    Rect::new(cx - base_r * 1.45, cy - base_r * 1.45, base_r * 2.9, base_r * 2.9),
                    base_r * 1.45,
                    self.brush_color.with_alpha(if is_dark { 0.16 } else { 0.14 }),
                );
                if self.layers.get(1).is_none_or(|l| l.2) {
                    let s2 = Rect::new(cx - base_r * 0.35, cy - base_r * 0.9, base_r * 1.25, base_r * 1.25);
                    p.shadow(s2, 18.0, Shadow::elevation(16.0, 4.0, accent.with_alpha(0.24)));
                    p.quad(s2)
                        .gradient(Gradient::diagonal(accent, peach))
                        .radius(18.0)
                        .border(1.2, Color::WHITE.with_alpha(0.45))
                        .draw();
                }
                if self.layers.first().is_none_or(|l| l.2) {
                    let s1 = Rect::new(cx - base_r, cy - base_r * 0.55, base_r * 1.45, base_r * 1.45);
                    p.shadow(s1, base_r * 0.42, Shadow::elevation(20.0, 6.0, self.brush_color.with_alpha(0.28)));
                    p.quad(s1)
                        .gradient(Gradient::diagonal(self.brush_color, sky))
                        .radius(base_r * 0.42)
                        .border(1.5, Color::WHITE.with_alpha(0.55))
                        .draw();
                }
                p.line(Point::new(cx, cy), Point::new(cx + 44.0, cy), 2.0, Color::hex(0xDC5574));
                p.line(Point::new(cx, cy), Point::new(cx, cy - 44.0), 2.0, mint);
                p.fill_rounded(Rect::new(cx - 4.0, cy - 4.0, 8.0, 8.0), 4.0, Color::WHITE);
                p.stroke_rounded(Rect::new(cx - 4.0, cy - 4.0, 8.0, 8.0), 4.0, Border::new(1.5, primary));

                let hud = Rect::new(vp.x + 12.0, vp.y + 12.0, 214.0, 26.0);
                p.quad(hud)
                    .fill((if is_dark { Color::hex(0x1B1E2C) } else { Color::WHITE }).with_alpha(0.92))
                    .border(1.0, border)
                    .radius(8.0)
                    .draw();
                p.text_centered(
                    &format!("Tuval · Araç: {} · F{:03}", self.active_tool, self.playhead.round() as i32),
                    hud,
                    10.8,
                    text_soft,
                    FontKind::Mono,
                );
                p.stroke_rounded(vp, 13.0, Border::new(1.0, border));
                return;
            }
            if slot != "spring_lab" {
                return;
            }
            let pad_x = 18.0;
            let label_w = 185.0;
            let track_x = vp.x + pad_x + label_w;
            let track_w = (vp.width - pad_x * 2.0 - label_w - 54.0).max(80.0);
            let row_h = (vp.height - 24.0) / 5.0;

            p.line(
                Point::new(track_x + 14.0, vp.y + 10.0),
                Point::new(track_x + 14.0, vp.bottom() - 10.0),
                1.0,
                border,
            );
            p.line(
                Point::new(track_x + track_w + 14.0, vp.y + 10.0),
                Point::new(track_x + track_w + 14.0, vp.bottom() - 10.0),
                1.0,
                primary.with_alpha(0.38),
            );

            for (i, &(lbl, col)) in labels.iter().enumerate() {
                let sp = self.race_springs[i];
                let y = vp.y + 12.0 + i as f32 * row_h;
                let cy = y + row_h * 0.5;

                p.text_left_center(lbl, Rect::new(vp.x + pad_x, y, label_w, row_h), 11.5, text_soft, FontKind::Mono);

                p.fill_rounded(Rect::new(track_x, cy - 2.0, track_w + 28.0, 4.0), 2.0, border);

                let stretch = (sp.velocity.abs() * 6.0).clamp(0.0, 26.0);
                let pill_w = 28.0 + stretch;
                let pill_x = track_x + sp.value * track_w - stretch * 0.5;
                let pill = Rect::new(pill_x, cy - 11.0, pill_w, 22.0);

                p.shadow(pill, 11.0, Shadow::elevation(6.0, 2.0, Color::BLACK.with_alpha(0.18)));
                p.quad(pill)
                    .fill(col)
                    .border(1.0, Color::WHITE.with_alpha(0.28))
                    .radius(11.0)
                    .draw();
            }
        });
    }

    fn ensure_shaders(&mut self, renderer: &mut Renderer) {
        if self.page == 4 && !self.shaders.contains_key("pastel_silk") {
            let silk = renderer.register_fragment_shader("pastel_silk", PASTEL_SILK_WGSL);
            self.shaders.insert("pastel_silk".into(), silk);
        }
    }

    fn render_headless_snapshot(
        mut self,
        out_path: &str,
        width: u32,
        height: u32,
        page: usize,
        theme_id: usize,
        modal_open: bool,
        drawer_open: bool,
        select_open: bool,
        ctx_open: bool,
        cmd_open: bool,
        show_toast: bool,
        acc1_open: bool,
        tab_underline: bool,
        win_border_w: Option<f32>,
        focus_tabs: usize,
    ) {
        let mut renderer =
            Renderer::new_headless(width, height).expect("headless wgpu renderer failed");

        self.page = page.min(6);
        self.ensure_shaders(&mut renderer);
        self.modal_open = modal_open;
        self.drawer_open = drawer_open;
        self.select_open_preview = select_open;
        self.ctx_open = ctx_open;
        self.cmd_open = cmd_open;
        self.tab_underline = tab_underline;
        if acc1_open {
            self.acc_open[1] = true;
        }
        if let Some(bw) = win_border_w {
            self.win_border_w = bw;
        }
        if theme_id >= 1 && theme_id <= 4 {
            self.is_dark_mode = false;
        }
        self.apply_theme_by_id(theme_id, None);
        self.workspace_h = (height as f32 - 130.0).max(620.0);
        if show_toast {
            self.kit_toast_msg = "Öğe silindi — Geri Alabilirsin.".into();
            self.kit_toast_open = true;
            self.kit_toast_timer = 3.2;
            self.kit_toast_duration = 3.2;
        }
        if self.page == 4 {
            self.race_target = 0.68;
            for s in &mut self.race_springs {
                s.set_target(self.race_target);
            }
        }
        self.sync_bindings();

        let logical_size = Size::new(width as f32, height as f32);
        // Step springs so enter animations settle cleanly before snapshot
        for step in 0..75 {
            self.elapsed = step as f32 * (1.0 / 60.0);
            for s in &mut self.race_springs {
                s.step(1.0 / 60.0);
            }
            self.sync_bindings();
            self.ui
                .update_with_measurer(1.0 / 60.0, logical_size, &self.bindings, &renderer.fonts);
        }

        // Optional keyboard Tab traversal to verify focus rings visually
        for _ in 0..focus_tabs {
            self.ui.on_key(Key::Tab, KeyState::Pressed, &self.bindings);
        }
        if focus_tabs > 0 {
            for _ in 0..20 {
                self.ui
                    .update_with_measurer(1.0 / 60.0, logical_size, &self.bindings, &renderer.fonts);
            }
        }

        let mut draw_list = DrawList::new();
        {
            let mut painter = Painter::new(
                &mut draw_list,
                &mut renderer.fonts,
                (width, height),
                1.0,
                Point::new(-1000.0, -1000.0),
                1.25,
            );
            self.render_ui(&mut painter);
        }
        renderer
            .save_png(out_path, &draw_list, 1.25, 1.0)
            .expect("failed to save headless PNG snapshot");
    }
}

impl TesseraApp for ShowcaseApp {
    fn init(&mut self, window: &WindowController, _renderer: &mut Renderer) {
        let snap = self.ui.hit_snapshot();
        window.set_hit_test(move |pos, size, is_maximized| {
            snap.read()
                .map(|s| s.classify(pos, size, is_maximized))
                .unwrap_or(HitTestRegion::Client)
        });
    }

    fn pre_render(&mut self, _ctx: &FrameContext<'_>, renderer: &mut Renderer) {
        self.ensure_shaders(renderer);
    }

    fn on_pointer(&mut self, event: PointerEvent, window: &WindowController) {
        match event {
            PointerEvent::Moved(pos) | PointerEvent::Pressed { position: pos, .. } => {
                self.last_pointer_pos = pos;
            }
            _ => {}
        }
        let (_, actions) = self.ui.on_pointer(event, &self.bindings);
        for act in actions {
            self.handle_action(act, window);
        }
        window.set_cursor(self.ui.cursor_icon());
    }

    fn on_modifiers(&mut self, modifiers: Modifiers, _window: &WindowController) {
        self.modifiers = modifiers;
        self.ui.on_modifiers(modifiers);
    }

    fn on_ime(&mut self, event: ImeEvent, window: &WindowController) {
        let (_, actions) = self.ui.on_ime(event, &self.bindings);
        for act in actions {
            self.handle_action(act, window);
        }
    }

    fn on_key(&mut self, key: Key, state: KeyState, window: &WindowController) {
        let (consumed, actions) = self.ui.on_key(key.clone(), state, &self.bindings);
        for act in actions {
            self.handle_action(act, window);
        }
        if consumed || state != KeyState::Pressed {
            return;
        }
        if self.modifiers.ctrl {
            if let Key::Character(ref s) = key {
                if s.eq_ignore_ascii_case("k") {
                    self.cmd_open = !self.cmd_open;
                    self.bindings_dirty = true;
                    return;
                }
            }
        }
        match key {
            Key::Space if self.page == 1 => {
                self.race_target = if self.race_target < 0.5 { 1.0 } else { 0.0 };
                for s in &mut self.race_springs {
                    s.set_target(self.race_target);
                }
            }
            Key::Escape if self.modal_open => {
                self.modal_open = false;
                self.bindings_dirty = true;
            }
            _ => {}
        }
    }

    fn update_with_measurer(
        &mut self,
        ctx: &mut FrameContext<'_>,
        measurer: &dyn TextMeasurer,
    ) -> bool {
        self.elapsed = ctx.time;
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
            self.is_dark_mode = ctx.system_appearance.is_dark;
            if self.theme_id == 0 {
                self.pending_radial_origin = Some(Point::new(ctx.size.width * 0.5, 22.0));
                self.apply_theme_by_id(0, Some(ctx.window));
            }
            self.bindings_dirty = true;
        }

        if let Some(origin) = self.pending_radial_origin.take() {
            ctx.start_radial_transition(origin);
        }

        let mut anim = false;

        if self.morph_state == 1 {
            self.morph_timer -= ctx.dt;
            if self.morph_timer <= 0.0 {
                self.morph_state = 2;
                self.morph_timer = 1.6;
                self.kit_toast_msg = "Derleme tamamlandı (0 hata)".into();
                self.kit_toast_action.clear();
                self.kit_toast_open = true;
                self.kit_toast_timer = 3.6;
                self.kit_toast_duration = 3.6;
                self.bindings_dirty = true;
            }
            anim = true;
        } else if self.morph_state == 2 {
            self.morph_timer -= ctx.dt;
            if self.morph_timer <= 0.0 {
                self.morph_state = 0;
                self.bindings_dirty = true;
            }
            anim = true;
        }

        if self.kit_toast_open {
            self.kit_toast_timer = (self.kit_toast_timer - ctx.dt).max(0.0);
            if self.kit_toast_timer <= 0.0 {
                self.kit_toast_open = false;
            }
            self.bindings_dirty = true;
            anim = true;
        }

        let now_square = ctx.window.is_snapped_or_maximized();
        if now_square != self.is_maximized {
            self.is_maximized = now_square;
            self.bindings_dirty = true;
        }
        let target_ws_h = (ctx.size.height - 130.0).max(620.0);
        if (target_ws_h - self.workspace_h).abs() > 1.0 {
            self.workspace_h = target_ws_h;
            self.bindings_dirty = true;
        }

        // Auto-expire toasts
        let before = self.toasts.len();
        self.toasts.retain(|t| t.expires_at > self.elapsed);
        if self.toasts.len() != before || !self.toasts.is_empty() {
            self.bindings_dirty = true;
            anim = true;
        }

        // Step animation lab springs
        for s in &mut self.race_springs {
            anim |= s.step(ctx.dt);
        }

        // Advance timeline playhead if playing
        if self.playing {
            self.playhead = (self.playhead + ctx.dt * 36.0) % 120.0;
            self.bindings_dirty = true;
            anim = true;
        }

        // Keep shader running smoothly on Animation Lab page
        if self.page == 4 {
            anim = true;
        }

        if self.bindings_dirty {
            self.sync_bindings();
            self.bindings_dirty = false;
            self.last_fps_push = self.elapsed;
        } else if (self.elapsed - self.last_fps_push) >= 0.30 {
            self.bindings
                .set_str("app.fps_label", format!("{:.0} FPS · GPU", self.fps_smooth));
            self.last_fps_push = self.elapsed;
        }
        anim |= self
            .ui
            .update_with_measurer(ctx.dt, ctx.size, &self.bindings, measurer);
        ctx.window.set_cursor(self.ui.cursor_icon());
        anim
    }

    fn render(&mut self, _ctx: &FrameContext<'_>, painter: &mut Painter<'_>) {
        self.render_ui(painter);
    }
}

fn main() {
    let prof = std::env::var_os("TESSERA_PROFILE").is_some();
    let t_main = std::time::Instant::now();
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--snapshot") {
        let out_path = args
            .get(pos + 1)
            .cloned()
            .unwrap_or_else(|| "snapshot.png".to_string());
        let get_usize = |flag: &str, default: usize| -> usize {
            args.iter()
                .position(|a| a == flag)
                .and_then(|i| args.get(i + 1))
                .and_then(|s| s.parse().ok())
                .unwrap_or(default)
        };
        let page = get_usize("--page", 0);
        let theme_id = get_usize("--theme", 0);
        let width = get_usize("--width", 1200) as u32;
        let height = get_usize("--height", 780) as u32;
        let focus_tabs = get_usize("--focus-tabs", 0);
        let modal_open = args.iter().any(|a| a == "--modal");
        let drawer_open = args.iter().any(|a| a == "--drawer");
        let select_open = args.iter().any(|a| a == "--select-open");
        let ctx_open = args.iter().any(|a| a == "--ctx-open");
        let cmd_open = args.iter().any(|a| a == "--cmd-open");
        let show_toast = args.iter().any(|a| a == "--toast");
        let acc1_open = args.iter().any(|a| a == "--acc1-open");
        let tab_underline = args.iter().any(|a| a == "--underline");
        let win_border_w = args
            .iter()
            .position(|a| a == "--border-w")
            .and_then(|i| args.get(i + 1))
            .and_then(|s| s.parse::<f32>().ok());

        let app = ShowcaseApp::new();
        let t_app = t_main.elapsed();
        app.render_headless_snapshot(
            &out_path,
            width,
            height,
            page,
            theme_id,
            modal_open,
            drawer_open,
            select_open,
            ctx_open,
            cmd_open,
            show_toast,
            acc1_open,
            tab_underline,
            win_border_w,
            focus_tabs,
        );
        if prof {
            eprintln!(
                "[tessera-prof] showcase: app_new={:.0}ms total_in_main={:.0}ms",
                t_app.as_secs_f64() * 1000.0,
                t_main.elapsed().as_secs_f64() * 1000.0
            );
        }
        return;
    }

    let app = ShowcaseApp::new();
    if prof {
        eprintln!(
            "[tessera-prof] showcase: app_new={:.0}ms",
            t_main.elapsed().as_secs_f64() * 1000.0
        );
    }

    let sys = query_system_appearance();
    let config = WindowConfig::new("Tessera — Matte Pastel Component & Animation Studio")
        .with_size(1200.0, 780.0)
        .with_min_size(860.0, 560.0)
        .with_chrome(ChromeMode::CustomBorderless)
        .with_corners(WindowCorners::Round)
        .with_native_border(NativeBorder::Hidden)
        .with_dark_mode(sys.is_dark);

    tessera::run(config, app);
}
