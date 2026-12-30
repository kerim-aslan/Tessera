#![cfg_attr(windows, windows_subsystem = "windows")]

//! Tessera Engine Demo — Matte Pastel System Theme & Custom GPU Chrome
//!
//! Demonstrates:
//! - Automatic Windows system accent + Light/Dark detection with OKLCH matte pastel filter (default ON, toggleable with `P`)
//! - Opt-in cursor reveal light (default OFF, toggleable with `L`)
//! - Full Windows custom borderless chrome (`WM_NCCALCSIZE`, `WM_NCHITTEST`, DWM shadow)
//! - Runtime control over window corners, border styling, and Mica/Acrylic backdrops
//! - Custom WGSL fragment shaders & spring physics animations

use tessera::prelude::*;

const TITLEBAR_HEIGHT: f32 = 44.0;
const RESIZE_GRIP: f32 = 7.0;
const CAPTION_BTN_W: f32 = 46.0;

/// Custom WGSL fragment shader: interactive holographic aurora that follows the cursor
/// and adapts live to the active Tessera theme accent colors.
const AURORA_SHADER_WGSL: &str = r#"
@fragment
fn fs_main(in: ShaderInput) -> @location(0) vec4<f32> {
    let mask = tessera_sdf_alpha(in);
    if (mask <= 0.001) {
        discard;
    }

    let uv = in.uv;
    let t = u.time * 0.65;

    // Cursor normalized inside this shader card (0..1)
    let cursor_uv = (u.cursor - u.rect.xy) / max(u.rect.zw, vec2<f32>(1.0));
    let mouse_dist = length((uv - cursor_uv) * vec2<f32>(u.rect.z / max(u.rect.w, 1.0), 1.0));
    let mouse_glow = exp(-mouse_dist * 3.2) * u.params3.x;

    // Layered smooth waves
    let w1 = sin(uv.x * 5.0 + t * 1.1 + sin(uv.y * 3.0 - t * 0.7)) * 0.5 + 0.5;
    let w2 = cos(uv.y * 4.2 - t * 0.9 + sin(uv.x * 4.5 + t * 0.5)) * 0.5 + 0.5;
    let w3 = sin((uv.x + uv.y) * 6.0 - t * 1.4) * 0.5 + 0.5;

    let base_col = u.params0.rgb;
    let accent_a = u.params1.rgb;
    let accent_b = u.params2.rgb;

    var col = mix(base_col, accent_a, w1 * 0.42 + w3 * 0.14);
    col = mix(col, accent_b, w2 * 0.34);

    // Subtle geometric tessellation grid shimmer
    let grid_px = abs(fract((in.local_px / max(u.scale, 1.0)) / 28.0) - 0.5);
    let grid_line = smoothstep(0.47, 0.5, max(grid_px.x, grid_px.y));
    col += mix(accent_a, accent_b, uv.x) * grid_line * 0.08;

    // Interactive cursor spotlight
    col += mix(accent_a, accent_b, 0.5) * mouse_glow * 0.45;

    // Soft glass top sheen
    let sheen = pow(max(1.0 - uv.y * 1.8, 0.0), 2.5) * 0.12;
    col += vec3<f32>(sheen);

    // Crisp luminous inner rim
    let d = tessera_sdf_dist(in);
    let rim = smoothstep(-2.0 * u.scale, 0.0, d) * 0.35;
    col += mix(accent_a, accent_b, uv.x) * rim;

    return vec4<f32>(col, mask);
}
"#;

/// Custom WGSL fragment shader: animated prismatic border around the entire window edge!
const PRISMATIC_BORDER_WGSL: &str = r#"
@fragment
fn fs_main(in: ShaderInput) -> @location(0) vec4<f32> {
    let dist = tessera_sdf_dist(in);
    let outer_alpha = clamp(0.5 - dist, 0.0, 1.0);
    let border_w = u.params0.x * u.scale;
    let inner_alpha = clamp(0.5 + dist + border_w, 0.0, 1.0);
    let ring = outer_alpha * inner_alpha;
    if (ring <= 0.001) {
        discard;
    }

    let angle = atan2(in.local_px.y, in.local_px.x);
    let wave = sin(angle * 2.0 - u.time * 2.2) * 0.5 + 0.5;
    let col = mix(u.params1.rgb, u.params2.rgb, wave);
    let pulse = 0.8 + 0.2 * sin(u.time * 3.0 + angle);
    return vec4<f32>(col * pulse, ring * u.params0.y);
}
"#;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BorderMode {
    AccentCrisp,
    ThickGradient,
    PrismaticShader,
    Borderless,
}

impl BorderMode {
    fn next(self) -> Self {
        match self {
            Self::AccentCrisp => Self::ThickGradient,
            Self::ThickGradient => Self::PrismaticShader,
            Self::PrismaticShader => Self::Borderless,
            Self::Borderless => Self::AccentCrisp,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::AccentCrisp => 0,
            Self::ThickGradient => 1,
            Self::PrismaticShader => 2,
            Self::Borderless => 3,
        }
    }
}

struct DemoApp {
    // Shaders
    aurora_shader: Option<ShaderId>,
    prismatic_border_shader: Option<ShaderId>,

    // Theme transition state (0=System Pastel, 1=System Raw, 2=Pastel Clay, 3=Velvet Dusk)
    themes: [Theme; 4],
    active_theme_idx: usize,
    from_theme: Theme,
    to_theme: Theme,
    theme_spring: Spring,
    pastel_filter: bool,
    reveal_light: bool,

    // Live window chrome controls
    border_mode: BorderMode,
    corners: WindowCorners,
    backdrop: SystemBackdrop,

    // Interactive animations
    cursor: Point,
    pending_radial_origin: Option<Point>,
    hover_springs: [Spring; 11], // 0..3 caption btns, 3..7 theme pills, 7..11 lab cards
    eq_springs: [Spring; 6],
    aurora_focus: Spring,
    close_requested: bool,
    window_size: Size,
}

impl DemoApp {
    fn new(sys: SystemAppearance) -> Self {
        let sys_pastel = Theme::from_system_color(sys.accent, sys.is_dark, true);
        let sys_raw = Theme::from_system_color(sys.accent, sys.is_dark, false);
        let clay = Theme::pastel_clay();
        let dusk = Theme::pastel_lavender();

        Self {
            aurora_shader: None,
            prismatic_border_shader: None,
            themes: [sys_pastel, sys_raw, clay, dusk],
            active_theme_idx: 0,
            from_theme: sys_pastel,
            to_theme: sys_pastel,
            theme_spring: Spring::new(1.0, SpringConfig::gentle()),
            pastel_filter: true,
            reveal_light: false,
            border_mode: BorderMode::AccentCrisp,
            corners: WindowCorners::Round,
            backdrop: SystemBackdrop::None,
            cursor: Point::new(-1000.0, -1000.0),
            pending_radial_origin: None,
            hover_springs: [Spring::new(0.0, SpringConfig::snappy()); 11],
            eq_springs: [
                Spring::new(0.45, SpringConfig::bouncy()),
                Spring::new(0.75, SpringConfig::bouncy()),
                Spring::new(0.55, SpringConfig::bouncy()),
                Spring::new(0.88, SpringConfig::bouncy()),
                Spring::new(0.62, SpringConfig::bouncy()),
                Spring::new(0.40, SpringConfig::bouncy()),
            ],
            aurora_focus: Spring::new(0.0, SpringConfig::gentle()),
            close_requested: false,
            window_size: Size::new(1120.0, 720.0),
        }
    }

    fn refresh_system_themes(&mut self, sys: SystemAppearance, window: &WindowController) {
        self.themes[0] = Theme::from_system_color(sys.accent, sys.is_dark, true);
        self.themes[1] = Theme::from_system_color(sys.accent, sys.is_dark, false);
        if self.active_theme_idx <= 1 {
            let idx = if self.pastel_filter { 0 } else { 1 };
            self.from_theme = self.current_theme();
            self.to_theme = self.themes[idx];
            self.active_theme_idx = idx;
            self.theme_spring.snap(0.0);
            self.theme_spring.set_target(1.0);
            window.set_dark_mode(self.to_theme.is_dark);
        }
    }

    fn current_theme(&self) -> Theme {
        self.from_theme.lerp(&self.to_theme, self.theme_spring.value)
    }

    fn switch_theme(&mut self, idx: usize, window: &WindowController) {
        if idx >= self.themes.len() || idx == self.active_theme_idx {
            return;
        }
        if idx == 0 {
            self.pastel_filter = true;
        } else if idx == 1 {
            self.pastel_filter = false;
        }
        let origin = if self.cursor.x > -100.0 && self.cursor.y > -100.0 {
            self.cursor
        } else {
            Point::new(self.window_size.width * 0.5, 22.0)
        };
        self.pending_radial_origin = Some(origin);
        self.from_theme = self.current_theme();
        self.to_theme = self.themes[idx];
        self.active_theme_idx = idx;
        self.theme_spring.snap(1.0);
        self.theme_spring.set_target(1.0);
        window.set_dark_mode(self.to_theme.is_dark);
    }

    fn caption_rects(size: Size) -> [Rect; 3] {
        let close = Rect::new(size.width - CAPTION_BTN_W, 0.0, CAPTION_BTN_W, TITLEBAR_HEIGHT);
        let max = Rect::new(
            size.width - CAPTION_BTN_W * 2.0,
            0.0,
            CAPTION_BTN_W,
            TITLEBAR_HEIGHT,
        );
        let min = Rect::new(
            size.width - CAPTION_BTN_W * 3.0,
            0.0,
            CAPTION_BTN_W,
            TITLEBAR_HEIGHT,
        );
        [min, max, close]
    }

    fn theme_pill_rects(size: Size) -> [Rect; 4] {
        let pill_w = 56.0;
        let pill_h = 24.0;
        let gap = 8.0;
        let total = pill_w * 4.0 + gap * 3.0;
        let start_x = (size.width - total) * 0.5;
        let y = (TITLEBAR_HEIGHT - pill_h) * 0.5;
        [
            Rect::new(start_x, y, pill_w, pill_h),
            Rect::new(start_x + pill_w + gap, y, pill_w, pill_h),
            Rect::new(start_x + (pill_w + gap) * 2.0, y, pill_w, pill_h),
            Rect::new(start_x + (pill_w + gap) * 3.0, y, pill_w, pill_h),
        ]
    }

    fn layout_rects(size: Size) -> (Rect, [Rect; 4]) {
        let pad = 24.0;
        let content_top = TITLEBAR_HEIGHT + 16.0;
        let content_w = (size.width - pad * 2.0).max(200.0);
        let content_h = (size.height - content_top - pad).max(200.0);

        let hero_h = (content_h * 0.56).max(160.0);
        let hero = Rect::new(pad, content_top, content_w, hero_h);

        let row_top = hero.bottom() + 18.0;
        let row_h = (content_h - hero_h - 18.0).max(96.0);
        let gap = 14.0;
        let card_w = (content_w - gap * 3.0) / 4.0;

        let cards = [
            Rect::new(pad, row_top, card_w, row_h),
            Rect::new(pad + (card_w + gap), row_top, card_w, row_h),
            Rect::new(pad + (card_w + gap) * 2.0, row_top, card_w, row_h),
            Rect::new(pad + (card_w + gap) * 3.0, row_top, card_w, row_h),
        ];

        (hero, cards)
    }

    fn current_corner_radius(&self, maximized: bool) -> f32 {
        if maximized {
            return 0.0;
        }
        match self.corners {
            WindowCorners::Round | WindowCorners::Default => 10.0,
            WindowCorners::RoundSmall => 5.0,
            WindowCorners::Square => 0.0,
        }
    }
}

impl TesseraApp for DemoApp {
    fn init(&mut self, window: &WindowController, renderer: &mut Renderer) {
        self.aurora_shader =
            Some(renderer.register_fragment_shader("tessera-aurora", AURORA_SHADER_WGSL));
        self.prismatic_border_shader = Some(
            renderer.register_fragment_shader("tessera-prismatic-border", PRISMATIC_BORDER_WGSL),
        );

        // Full custom hit-testing: 8-direction resize grips + custom interactive buttons + draggable caption.
        window.set_hit_test(|pos, size, is_maximized| {
            if !is_maximized {
                let left = pos.x < RESIZE_GRIP;
                let right = pos.x >= size.width - RESIZE_GRIP;
                let top = pos.y < RESIZE_GRIP;
                let bottom = pos.y >= size.height - RESIZE_GRIP;

                match (left, right, top, bottom) {
                    (true, _, true, _) => return HitTestRegion::ResizeNorthWest,
                    (_, true, true, _) => return HitTestRegion::ResizeNorthEast,
                    (true, _, _, true) => return HitTestRegion::ResizeSouthWest,
                    (_, true, _, true) => return HitTestRegion::ResizeSouthEast,
                    (true, _, _, _) => return HitTestRegion::ResizeWest,
                    (_, true, _, _) => return HitTestRegion::ResizeEast,
                    (_, _, true, _) => return HitTestRegion::ResizeNorth,
                    (_, _, _, true) => return HitTestRegion::ResizeSouth,
                    _ => {}
                }
            }

            if pos.y < TITLEBAR_HEIGHT {
                // Keep caption buttons and centered theme pills interactive as Client hits
                let caption_btns = DemoApp::caption_rects(size);
                for btn in caption_btns {
                    if btn.contains(pos) {
                        return HitTestRegion::Client;
                    }
                }
                let pills = DemoApp::theme_pill_rects(size);
                for pill in pills {
                    if pill.contains(pos) {
                        return HitTestRegion::Client;
                    }
                }
                return HitTestRegion::Caption;
            }

            HitTestRegion::Client
        });
    }

    fn on_pointer(&mut self, event: PointerEvent, window: &WindowController) {
        match event {
            PointerEvent::Moved(pos) => {
                self.cursor = pos;
            }
            PointerEvent::Left => {
                self.cursor = Point::new(-1000.0, -1000.0);
            }
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position,
                ..
            } => {
                self.cursor = position;
                let size = self.window_size;

                // Caption buttons
                let [min_r, max_r, close_r] = Self::caption_rects(size);
                if min_r.contains(position) {
                    window.minimize();
                    return;
                }
                if max_r.contains(position) {
                    window.toggle_maximize();
                    return;
                }
                if close_r.contains(position) {
                    self.close_requested = true;
                    return;
                }

                // Theme switcher pills in titlebar
                let pills = Self::theme_pill_rects(size);
                for (i, pill) in pills.iter().enumerate() {
                    if pill.contains(position) {
                        self.switch_theme(i, window);
                        return;
                    }
                }

                // Bottom interactive control cards
                let (_hero, cards) = Self::layout_rects(size);

                // Card 0: Cycle Window Border Style (live GPU border control!)
                if cards[0].contains(position) {
                    self.border_mode = self.border_mode.next();
                    return;
                }

                // Card 1: Cycle Windows 11 DWM Corner Rounding
                if cards[1].contains(position) {
                    self.corners = match self.corners {
                        WindowCorners::Round => WindowCorners::RoundSmall,
                        WindowCorners::RoundSmall => WindowCorners::Square,
                        WindowCorners::Square | WindowCorners::Default => WindowCorners::Round,
                    };
                    window.set_corners(self.corners);
                    return;
                }

                // Card 2: Cycle Windows 11 System Backdrop (Opaque / Mica / Acrylic)
                if cards[2].contains(position) {
                    self.backdrop = match self.backdrop {
                        SystemBackdrop::None => SystemBackdrop::Mica,
                        SystemBackdrop::Mica => SystemBackdrop::Acrylic,
                        SystemBackdrop::Acrylic | SystemBackdrop::MicaAlt => SystemBackdrop::None,
                    };
                    window.set_backdrop(self.backdrop);
                    return;
                }

                // Card 3: Trigger bouncy spring wave
                if cards[3].contains(position) {
                    for (i, s) in self.eq_springs.iter_mut().enumerate() {
                        let next = ((s.target * 1.73 + 0.29 * (i as f32 + 1.0)) % 0.78) + 0.18;
                        s.velocity += if i % 2 == 0 { 6.5 } else { -5.0 };
                        s.set_target(next);
                    }
                }
            }
            _ => {}
        }
    }

    fn on_key(&mut self, key: Key, state: KeyState, window: &WindowController) {
        if state != KeyState::Pressed {
            return;
        }
        match key {
            Key::Escape => self.close_requested = true,
            Key::Character(ref s) if s == "1" => self.switch_theme(0, window),
            Key::Character(ref s) if s == "2" => self.switch_theme(1, window),
            Key::Character(ref s) if s == "3" => self.switch_theme(2, window),
            Key::Character(ref s) if s == "4" => self.switch_theme(3, window),
            Key::Character(ref s) if s.eq_ignore_ascii_case("p") => {
                self.pastel_filter = !self.pastel_filter;
                self.switch_theme(if self.pastel_filter { 0 } else { 1 }, window);
            }
            Key::Character(ref s) if s.eq_ignore_ascii_case("l") => {
                self.reveal_light = !self.reveal_light;
            }
            Key::Space => {
                self.border_mode = self.border_mode.next();
            }
            _ => {}
        }
    }

    fn update(&mut self, ctx: &mut FrameContext<'_>) -> bool {
        self.window_size = ctx.size;
        if self.close_requested {
            ctx.should_close = true;
            return false;
        }
        if ctx.system_appearance_changed {
            self.pending_radial_origin = Some(Point::new(ctx.size.width * 0.5, 22.0));
            self.refresh_system_themes(ctx.system_appearance, ctx.window);
        }
        if let Some(origin) = self.pending_radial_origin.take() {
            ctx.start_radial_transition(origin);
        }

        self.theme_spring.step(ctx.dt);

        let caption_btns = Self::caption_rects(ctx.size);
        let pills = Self::theme_pill_rects(ctx.size);
        let (hero, cards) = Self::layout_rects(ctx.size);

        for i in 0..3 {
            self.hover_springs[i].set_target(if caption_btns[i].contains(ctx.cursor) {
                1.0
            } else {
                0.0
            });
            self.hover_springs[i].step(ctx.dt);
        }

        for i in 0..4 {
            self.hover_springs[3 + i].set_target(if pills[i].contains(ctx.cursor) {
                1.0
            } else {
                0.0
            });
            self.hover_springs[3 + i].step(ctx.dt);
        }

        for i in 0..4 {
            self.hover_springs[7 + i].set_target(if cards[i].contains(ctx.cursor) {
                1.0
            } else {
                0.0
            });
            self.hover_springs[7 + i].step(ctx.dt);
        }

        self.aurora_focus.set_target(if self.reveal_light && hero.contains(ctx.cursor) {
            1.0
        } else {
            0.0
        });
        self.aurora_focus.step(ctx.dt);

        for s in &mut self.eq_springs {
            s.step(ctx.dt);
        }

        // Keep rendering smoothly for live WGSL shaders
        true
    }

    fn render(&mut self, ctx: &FrameContext<'_>, painter: &mut Painter<'_>) {
        let theme = self.current_theme();
        let p = theme.palette;
        let size = ctx.size;
        let win_rect = Rect::new(0.0, 0.0, size.width, size.height);
        let win_radius = self.current_corner_radius(ctx.maximized);

        // When Mica/Acrylic backdrop is enabled, lower background alpha so Windows 11 glass shows through.
        let bg_alpha = match self.backdrop {
            SystemBackdrop::None => 1.0,
            SystemBackdrop::Mica => 0.72,
            SystemBackdrop::Acrylic | SystemBackdrop::MicaAlt => 0.52,
        };
        painter.clear(p.bg_base.with_alpha(bg_alpha));

        // --- Custom TitleBar (Matte Pastel) ---
        let titlebar_rect = Rect::new(0.0, 0.0, size.width, TITLEBAR_HEIGHT);
        painter
            .quad(titlebar_rect)
            .fill(p.bg_base.with_alpha(bg_alpha))
            .draw();
        // Hairline separator beneath titlebar
        painter.fill_rounded(
            Rect::new(0.0, TITLEBAR_HEIGHT - 1.0, size.width, 1.0),
            0.0,
            p.border_subtle,
        );

        // Tessera Geometric Brand Mark (top-left)
        let bx = 16.0;
        let by = 11.0;
        painter.fill_rounded(Rect::new(bx, by, 9.0, 9.0), 2.5, p.accent);
        painter.fill_rounded(Rect::new(bx + 11.0, by, 9.0, 9.0), 2.5, p.accent);
        painter.fill_rounded(Rect::new(bx, by + 11.0, 9.0, 9.0), 2.5, p.accent);
        painter.fill_rounded(Rect::new(bx + 11.0, by + 11.0, 9.0, 9.0), 2.5, p.accent.with_alpha(0.42));

        painter.text_left_center(
            "Tessera Demo",
            Rect::new(bx + 28.0, 0.0, 120.0, TITLEBAR_HEIGHT),
            13.5,
            p.text_primary,
            FontKind::Bold,
        );

        // Status pill showing Pastel Filter (P) & Reveal Light (L)
        let status_lbl = format!(
            "Pastel(P): {}  ·  Işık(L): {}",
            if self.pastel_filter { "Açık" } else { "Kapalı" },
            if self.reveal_light { "Açık" } else { "Kapalı" }
        );
        let status_r = Rect::new(bx + 148.0, 10.0, 198.0, 24.0);
        painter
            .quad(status_r)
            .fill(p.bg_elevated)
            .border(1.0, p.border_subtle)
            .radius(6.0)
            .draw();
        painter.text_centered(&status_lbl, status_r, 11.0, p.text_secondary, FontKind::Regular);

        // Centered Theme Switcher Pills (System Pastel / System Raw / Pastel Clay / Velvet Dusk)
        let pills = Self::theme_pill_rects(size);
        for (i, pill) in pills.iter().enumerate() {
            let t = self.themes[i];
            let hover = self.hover_springs[3 + i].value;
            let active = i == self.active_theme_idx;
            let lift = hover * 1.5;
            let r = pill.translate(0.0, -lift);

            painter
                .quad(r)
                .fill(t.palette.bg_elevated)
                .border(
                    if active { 1.6 } else { 1.0 },
                    if active {
                        t.palette.accent
                    } else {
                        p.border_subtle.lerp(p.border_strong, hover)
                    },
                )
                .radius(12.0)
                .draw();

            // Dual swatch dots inside each theme pill
            painter.fill_rounded(
                Rect::new(r.x + 12.0, r.y + 6.0, 12.0, 12.0),
                6.0,
                t.palette.accent,
            );
            painter.fill_rounded(
                Rect::new(r.x + 28.0, r.y + 6.0, 12.0, 12.0),
                6.0,
                t.palette.accent_secondary,
            );
        }

        // Custom Window Caption Buttons (Minimize, Maximize, Close)
        let [min_r, max_r, close_r] = Self::caption_rects(size);

        // Minimize
        let h_min = self.hover_springs[0].value;
        if h_min > 0.01 {
            painter.fill_rounded(min_r.inset(4.0), 6.0, p.bg_hover.with_alpha(h_min));
        }
        painter.fill_rounded(
            Rect::new(min_r.center().x - 6.0, min_r.center().y, 12.0, 1.8),
            1.0,
            p.text_primary.with_alpha(0.75 + 0.25 * h_min),
        );

        // Maximize / Restore
        let h_max = self.hover_springs[1].value;
        if h_max > 0.01 {
            painter.fill_rounded(max_r.inset(4.0), 6.0, p.bg_hover.with_alpha(h_max));
        }
        let max_icon = Rect::new(max_r.center().x - 5.5, max_r.center().y - 5.5, 11.0, 11.0);
        painter.stroke_rounded(
            max_icon,
            if ctx.maximized { 3.0 } else { 2.0 },
            Border::new(1.6, p.text_primary.with_alpha(0.75 + 0.25 * h_max)),
        );

        // Close
        let h_close = self.hover_springs[2].value;
        if h_close > 0.01 {
            painter.fill_rounded(close_r.inset(4.0), 6.0, p.danger.with_alpha(0.9 * h_close));
        }
        let cx = close_r.center().x;
        let cy = close_r.center().y;
        let close_fg = p.text_primary.lerp(Color::WHITE, h_close);
        // Clean geometric close emblem (dual intersecting pills + center dot)
        painter.fill_rounded(Rect::new(cx - 5.5, cy - 5.5, 11.0, 11.0), 5.5, close_fg.with_alpha(0.18));
        painter.stroke_rounded(
            Rect::new(cx - 5.0, cy - 5.0, 10.0, 10.0),
            5.0,
            Border::new(1.8, close_fg),
        );

        // --- Hero Matte Pastel Architectural Canvas ---
        let (hero, cards) = Self::layout_rects(size);
        let mut hero_q = painter
            .quad(hero)
            .fill(theme.surface_high())
            .border(1.0, p.border_subtle)
            .radius(theme.radius.lg);
        if self.reveal_light {
            hero_q = hero_q.reveal_light(if theme.is_dark { 0.09 } else { 0.07 }, 220.0);
        }
        hero_q.draw();

        // Subtle matte architectural grid inside Hero panel
        let grid_col = p.border_subtle.with_alpha(if theme.is_dark { 0.35 } else { 0.45 });
        let mut gx = hero.x + 28.0;
        while gx < hero.right() - 4.0 {
            painter.line(Point::new(gx, hero.y + 8.0), Point::new(gx, hero.bottom() - 8.0), 1.0, grid_col);
            gx += 28.0;
        }
        let mut gy = hero.y + 28.0;
        while gy < hero.bottom() - 4.0 {
            painter.line(Point::new(hero.x + 8.0, gy), Point::new(hero.right() - 8.0, gy), 1.0, grid_col);
            gy += 28.0;
        }

        // Centered Matte Pastel Hero Card Info
        let hero_badge = Rect::new(hero.x + 24.0, hero.y + 24.0, 176.0, 24.0);
        painter
            .quad(hero_badge)
            .fill(theme.primary_container())
            .radius(12.0)
            .draw();
        painter.text_centered(
            "Matte Pastel Craft · v1.0",
            hero_badge,
            11.0,
            theme.on_primary_container(),
            FontKind::Bold,
        );
        painter.text_left_center(
            "Sistem Rengi + OKLCH Mat Pastel Motoru",
            Rect::new(hero.x + 24.0, hero.y + 56.0, hero.width - 48.0, 32.0),
            20.0,
            p.text_primary,
            FontKind::Bold,
        );
        painter.text_left_center(
            "Sıfır glow, sakin mat pastel yüzeyler, kesilebilir yay fiziği ve opt-in imleç ışığı (L tuşu). 1-4 temalar · P pastel filtresi.",
            Rect::new(hero.x + 24.0, hero.y + 92.0, hero.width - 48.0, 24.0),
            12.5,
            p.text_secondary,
            FontKind::Regular,
        );

        // 5-level M3 tonal surface strip inside Hero
        let strip_y = hero.y + 134.0;
        let strip_gap = 10.0;
        let sw_w = ((hero.width - 48.0 - strip_gap * 4.0) / 5.0).max(60.0);
        let levels = [
            ("1. Lowest", theme.surface_lowest()),
            ("2. Low", theme.surface_low()),
            ("3. Surface", p.bg_surface),
            ("4. High", theme.surface_high()),
            ("5. Highest", theme.surface_highest()),
        ];
        for (li, (lbl, col)) in levels.iter().enumerate() {
            let sr = Rect::new(hero.x + 24.0 + li as f32 * (sw_w + strip_gap), strip_y, sw_w, 56.0);
            painter
                .quad(sr)
                .fill(*col)
                .border(1.0, p.border_subtle)
                .radius(8.0)
                .draw();
            painter.text_left_center(lbl, Rect::new(sr.x + 12.0, sr.y, sr.width - 24.0, sr.height), 11.5, p.text_primary, FontKind::Bold);
        }

        // Bottom HUD bar inside Hero panel
        let hud = Rect::new(hero.x + 24.0, hero.bottom() - 56.0, 290.0, 36.0);
        painter
            .quad(hud)
            .fill(theme.surface_low())
            .border(1.0, p.border_subtle)
            .radius(theme.radius.sm)
            .draw();
        let active_name = match self.active_theme_idx {
            0 => "Sistem (Mat Pastel)",
            1 => "Sistem (Ham Renk)",
            2 => "Warm Clay",
            _ => "Velvet Dusk",
        };
        painter.text_left_center(
            &format!("Aktif Tema: {active_name}"),
            Rect::new(hud.x + 14.0, hud.y, hud.width - 28.0, hud.height),
            12.0,
            p.text_primary,
            FontKind::Bold,
        );

        // --- Bottom 4 Interactive Control Cards ---
        for (i, base_card) in cards.iter().enumerate() {
            let hover = self.hover_springs[7 + i].value;
            let card = base_card.translate(0.0, -hover * 4.0);

            painter.shadow(
                card,
                theme.radius.lg,
                Shadow::elevation(
                    12.0 + hover * 6.0,
                    4.0 + hover * 2.0,
                    Color::BLACK.with_alpha(if theme.is_dark { 0.24 } else { 0.08 }),
                ),
            );

            let mut card_q = painter
                .quad(card)
                .fill(p.bg_elevated.lerp(p.bg_hover, hover * 0.5))
                .border(
                    1.0 + hover * 0.5,
                    p.border_subtle.lerp(p.accent, hover * 0.65),
                )
                .radius(theme.radius.lg);
            if self.reveal_light {
                card_q = card_q.reveal_light(if theme.is_dark { 0.09 } else { 0.07 }, 160.0);
            }
            card_q.draw();

            let inner = card.inset(16.0);

            match i {
                // Card 0: Window Border Style Selector
                0 => {
                    let preview = Rect::new(inner.x, inner.y, 44.0, 32.0);
                    let preview_bw = match self.border_mode {
                        BorderMode::AccentCrisp => 1.5,
                        BorderMode::ThickGradient => 3.0,
                        BorderMode::PrismaticShader => 2.5,
                        BorderMode::Borderless => 0.0,
                    };
                    painter
                        .quad(preview)
                        .fill(p.bg_base)
                        .border(preview_bw, p.accent)
                        .radius(6.0)
                        .draw();
                    painter.text_left_center("Pencere Çerçevesi", Rect::new(inner.x, inner.y + 42.0, inner.width, 20.0), 13.0, p.text_primary, FontKind::Bold);
                    painter.text_left_center("Tıkla: ince / kalın / shader", Rect::new(inner.x, inner.y + 62.0, inner.width, 18.0), 11.2, p.text_secondary, FontKind::Regular);
                    draw_state_dots(painter, inner, 4, self.border_mode.index(), p.accent, p.border_strong);
                }

                // Card 1: Window Corner Rounding Selector (Round / Small / Square)
                1 => {
                    let preview_r = match self.corners {
                        WindowCorners::Round | WindowCorners::Default => 10.0,
                        WindowCorners::RoundSmall => 5.0,
                        WindowCorners::Square => 0.0,
                    };
                    let active_idx = match self.corners {
                        WindowCorners::Round | WindowCorners::Default => 0,
                        WindowCorners::RoundSmall => 1,
                        WindowCorners::Square => 2,
                    };
                    painter
                        .quad(Rect::new(inner.x, inner.y, 44.0, 32.0))
                        .fill(theme.primary_container())
                        .border(1.2, p.accent)
                        .radius(preview_r)
                        .draw();
                    painter.text_left_center("Win11 DWM Köşe", Rect::new(inner.x, inner.y + 42.0, inner.width, 20.0), 13.0, p.text_primary, FontKind::Bold);
                    painter.text_left_center("Yuvarlak / Hafif / Keskin", Rect::new(inner.x, inner.y + 62.0, inner.width, 18.0), 11.2, p.text_secondary, FontKind::Regular);
                    draw_state_dots(painter, inner, 3, active_idx, p.accent, p.border_strong);
                }

                // Card 2: DWM System Backdrop Selector (Opaque / Mica / Acrylic)
                2 => {
                    let active_idx = match self.backdrop {
                        SystemBackdrop::None => 0,
                        SystemBackdrop::Mica => 1,
                        SystemBackdrop::Acrylic | SystemBackdrop::MicaAlt => 2,
                    };
                    painter.fill_rounded(
                        Rect::new(inner.x, inner.y + 4.0, 28.0, 26.0),
                        6.0,
                        theme.ok_container(),
                    );
                    painter
                        .quad(Rect::new(inner.x + 14.0, inner.y, 28.0, 26.0))
                        .fill(p.bg_surface.with_alpha(0.72))
                        .border(1.2, p.border_strong)
                        .radius(6.0)
                        .draw();
                    painter.text_left_center("Arka Plan Materyali", Rect::new(inner.x, inner.y + 42.0, inner.width, 20.0), 13.0, p.text_primary, FontKind::Bold);
                    painter.text_left_center("Opak / Mica / Acrylic", Rect::new(inner.x, inner.y + 62.0, inner.width, 18.0), 11.2, p.text_secondary, FontKind::Regular);
                    draw_state_dots(painter, inner, 3, active_idx, p.success, p.border_strong);
                }

                // Card 3: Bouncy Spring Physics Visualizer
                3 => {
                    let bar_count = self.eq_springs.len();
                    let gap = 6.0;
                    let bar_w = ((inner.width - gap * (bar_count as f32 - 1.0)) / bar_count as f32)
                        .clamp(6.0, 24.0);
                    let max_h = (inner.height - 6.0).max(24.0);
                    for (bi, s) in self.eq_springs.iter().enumerate() {
                        let frac = s.value.clamp(0.12, 1.0);
                        let h = max_h * frac;
                        let x = inner.x + bi as f32 * (bar_w + gap);
                        let y = inner.bottom() - h;
                        let t_col = bi as f32 / (bar_count as f32 - 1.0);
                        painter
                            .quad(Rect::new(x, y, bar_w, h))
                            .gradient(Gradient::vertical(
                                p.accent.lerp(p.accent_secondary, t_col),
                                p.accent.with_alpha(0.35),
                            ))
                            .radius(bar_w * 0.45)
                            .draw();
                    }
                }
                _ => {}
            }
        }

        // --- Custom Window Border Overlay (100% owned by Tessera!) ---
        match self.border_mode {
            BorderMode::AccentCrisp => {
                let col = if ctx.focused {
                    theme.chrome.border_focused
                } else {
                    theme.chrome.border_unfocused
                };
                painter.stroke_rounded(win_rect, win_radius, Border::new(1.5, col));
            }
            BorderMode::ThickGradient => {
                let col = if ctx.focused {
                    p.accent
                } else {
                    p.border_strong
                };
                painter.stroke_rounded(win_rect, win_radius, Border::new(3.0, col));
                painter.stroke_rounded(
                    win_rect.inset(3.0),
                    (win_radius - 2.0).max(0.0),
                    Border::new(1.0, p.accent_secondary.with_alpha(0.55)),
                );
            }
            BorderMode::PrismaticShader => {
                if let Some(border_shader) = self.prismatic_border_shader {
                    let alpha = if ctx.focused { 0.92 } else { 0.35 };
                    let params = ShaderParams::new()
                        .with(0, [2.2, alpha, 0.0, 0.0])
                        .with(1, p.accent.to_linear_array())
                        .with(2, p.accent_secondary.to_linear_array());
                    painter.custom_shader(border_shader, win_rect, win_radius, params);
                }
            }
            BorderMode::Borderless => {
                // Zero border — pure edge-to-edge canvas
            }
        }
    }
}

fn draw_state_dots(
    painter: &mut Painter<'_>,
    inner: Rect,
    count: usize,
    active: usize,
    active_color: Color,
    inactive_color: Color,
) {
    let y = inner.bottom() - 10.0;
    for i in 0..count {
        let is_active = i == active;
        let w = if is_active { 22.0 } else { 8.0 };
        let mut x = inner.x;
        for prev in 0..i {
            x += if prev == active { 22.0 } else { 8.0 } + 6.0;
        }
        painter.fill_rounded(
            Rect::new(x, y, w, 8.0),
            4.0,
            if is_active {
                active_color
            } else {
                inactive_color
            },
        );
    }
}

fn main() {
    let sys = query_system_appearance();
    let config = WindowConfig::new("Tessera — Matte Pastel System Demo")
        .with_size(1120.0, 720.0)
        .with_min_size(640.0, 440.0)
        .with_chrome(ChromeMode::CustomBorderless)
        .with_corners(WindowCorners::Round)
        .with_native_border(NativeBorder::Hidden)
        .with_dark_mode(sys.is_dark);

    tessera::run(config, DemoApp::new(sys));
}
