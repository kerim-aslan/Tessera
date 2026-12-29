//! Application lifecycle and event loop runner integrating `tessera-window` and `tessera-render`.

use std::sync::Arc;
use std::time::Instant;

use tessera_core::{
    DeviceEvent, FileDropEvent, ImeEvent, Key, KeyState, Modifiers, MouseButton, Point,
    PointerEvent, Size, TextMeasurer,
};
use tessera_render::{DrawList, FontAtlas, Painter, Renderer, RendererConfig};
use tessera_window::{
    query_system_appearance, ChromeMode, SystemAppearance, SystemBackdrop, WindowConfig,
    WindowController,
};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{
    DeviceEvent as WinitDeviceEvent, DeviceId, ElementState, Ime, MouseButton as WinitButton,
    MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as WinitKey, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Window, WindowId};

/// Per-frame state passed into `TesseraApp::update` and `TesseraApp::render`.
pub struct FrameContext<'a> {
    pub window: &'a WindowController,
    pub size: Size,
    pub scale: f32,
    pub dt: f32,
    pub time: f32,
    pub cursor: Point,
    pub modifiers: Modifiers,
    pub focused: bool,
    pub maximized: bool,
    pub system_appearance: SystemAppearance,
    pub system_appearance_changed: bool,
    pub should_close: bool,
    radial_transition_request: Option<(Point, f32)>,
}

impl FrameContext<'_> {
    /// Requests a GPU circular radial reveal transition (420ms, matching the design spec)
    /// expanding from `origin` in logical window coordinates.
    pub fn start_radial_transition(&mut self, origin: Point) {
        self.radial_transition_request = Some((origin, 0.42));
    }

    /// Requests a GPU circular radial reveal transition with a custom duration in seconds.
    pub fn start_radial_transition_with_duration(&mut self, origin: Point, duration: f32) {
        self.radial_transition_request = Some((origin, duration.max(0.05)));
    }
}

/// Core trait implemented by Tessera applications.
pub trait TesseraApp {
    /// Called once after the window and GPU renderer are ready.
    /// Register custom WGSL shaders and custom window hit-test callbacks here.
    fn init(&mut self, _window: &WindowController, _renderer: &mut Renderer) {}

    fn on_pointer(&mut self, _event: PointerEvent, _window: &WindowController) {}

    /// Called for raw OS device events (e.g. unclipped `MouseMotion` deltas for 3D orbit/fly).
    fn on_device(&mut self, _event: DeviceEvent, _window: &WindowController) {}

    fn on_key(&mut self, _key: Key, _state: KeyState, _window: &WindowController) {}

    /// Called whenever Shift / Ctrl / Alt / Super modifier keys change.
    fn on_modifiers(&mut self, _modifiers: Modifiers, _window: &WindowController) {}

    /// Called for IME composition / commit events (accented & CJK input).
    fn on_ime(&mut self, _event: ImeEvent, _window: &WindowController) {}

    /// Called for OS external file drag-and-drop events (`HoveredFile`, `DroppedFile`, `Cancelled`).
    fn on_file_drop(&mut self, _event: FileDropEvent, _window: &WindowController) {}

    /// Optional AccessKit UI Automation action handler (when built with `--features accesskit`).
    #[cfg(feature = "accesskit")]
    fn on_accesskit_action(
        &mut self,
        _request: accesskit::ActionRequest,
        _window: &WindowController,
    ) {
    }

    /// Optional AccessKit tree update source called after each render (when built with `--features accesskit`).
    #[cfg(feature = "accesskit")]
    fn take_accesskit_update(&mut self, _scale: f64) -> Option<accesskit::TreeUpdate> {
        None
    }

    /// Advance animations and app state. Return `true` to request continuous frames.
    fn update(&mut self, _ctx: &mut FrameContext<'_>) -> bool {
        false
    }

    /// Optional update hook that also provides exact GPU font metrics (`TextMeasurer`)
    /// for accurate layout measurement and text caret hit-testing.
    fn update_with_measurer(
        &mut self,
        ctx: &mut FrameContext<'_>,
        _measurer: &dyn TextMeasurer,
    ) -> bool {
        self.update(ctx)
    }

    /// Optional GPU resource hook run right before `render` (e.g. dynamic pixel-art texture uploads).
    fn pre_render(&mut self, _ctx: &FrameContext<'_>, _renderer: &mut Renderer) {}

    /// Record GPU draw commands for the current frame.
    fn render(&mut self, ctx: &FrameContext<'_>, painter: &mut Painter<'_>);
}

struct Runner<A: TesseraApp> {
    config: WindowConfig,
    app: A,
    font_handle: Option<std::thread::JoinHandle<FontAtlas>>,
    controller: Option<WindowController>,
    renderer: Option<Renderer>,
    draw_list: DrawList,
    start_time: Instant,
    last_frame: Instant,
    cursor: Point,
    modifiers: Modifiers,
    focused: bool,
    continuous_redraw: bool,
    system_appearance: SystemAppearance,
    last_appearance_ver: u64,
    pending_appearance_change: bool,
}

impl<A: TesseraApp> ApplicationHandler for Runner<A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.controller.is_some() {
            return;
        }

        let decorations = self.config.chrome != ChromeMode::RawFrameless;
        let transparent = self.config.transparent
            || self.config.chrome == ChromeMode::RawFrameless
            || self.config.backdrop != SystemBackdrop::None;

        let mut attrs = Window::default_attributes()
            .with_title(&self.config.title)
            .with_inner_size(LogicalSize::new(
                self.config.size.width as f64,
                self.config.size.height as f64,
            ))
            .with_decorations(decorations)
            .with_transparent(transparent)
            .with_resizable(self.config.resizable)
            .with_visible(false);

        if let Some(min) = self.config.min_size {
            attrs = attrs.with_min_inner_size(LogicalSize::new(
                min.width as f64,
                min.height as f64,
            ));
        }

        let prof = std::env::var_os("TESSERA_PROFILE").is_some();
        let t0 = Instant::now();
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("Failed to create Tessera window"),
        );
        window.set_ime_allowed(true);
        let t_win = t0.elapsed();

        let controller = WindowController::new(window.clone(), &self.config);
        let t_ctrl = t0.elapsed();
        let mut renderer = Renderer::new_with_config(
            window.clone(),
            RendererConfig {
                transparent,
                backend: self.config.backend,
                present_mode: self.config.present_mode,
            },
            self.font_handle.take(),
        )
        .expect("Failed to initialize wgpu renderer");
        let t_rend = t0.elapsed();

        self.app.init(&controller, &mut renderer);
        let t_init = t0.elapsed();

        // Render frame 0 before revealing the window so there is zero white/blank flash on open.
        let mut init_ctx = FrameContext {
            window: &controller,
            size: controller.logical_size(),
            scale: controller.scale_factor().max(1.0),
            dt: 1.0 / 60.0,
            time: 0.0,
            cursor: self.cursor,
            modifiers: self.modifiers,
            focused: self.focused,
            maximized: controller.is_maximized(),
            system_appearance: self.system_appearance,
            system_appearance_changed: false,
            should_close: false,
            radial_transition_request: None,
        };
        renderer.set_transparent(controller.needs_transparent_surface());
        self.continuous_redraw = self.app.update_with_measurer(&mut init_ctx, &renderer.fonts);
        let t_upd = t0.elapsed();
        self.app.pre_render(&init_ctx, &mut renderer);
        let phys = renderer.surface_size();
        {
            let mut painter = Painter::new(
                &mut self.draw_list,
                &mut renderer.fonts,
                phys,
                init_ctx.scale,
                init_ctx.cursor,
                0.0,
            );
            self.app.render(&init_ctx, &mut painter);
        }
        let t_paint = t0.elapsed();
        renderer.render(&self.draw_list, 0.0, init_ctx.scale);
        let t_pres = t0.elapsed();

        window.set_visible(true);
        if prof {
            eprintln!(
                "[tessera-prof] app: win={:.0}ms ctrl={:.0}ms renderer={:.0}ms init={:.0}ms f0_upd={:.0}ms f0_paint={:.0}ms f0_pres={:.0}ms TOTAL={:.0}ms",
                t_win.as_secs_f64() * 1000.0,
                (t_ctrl - t_win).as_secs_f64() * 1000.0,
                (t_rend - t_ctrl).as_secs_f64() * 1000.0,
                (t_init - t_rend).as_secs_f64() * 1000.0,
                (t_upd - t_init).as_secs_f64() * 1000.0,
                (t_paint - t_upd).as_secs_f64() * 1000.0,
                (t_pres - t_paint).as_secs_f64() * 1000.0,
                t_pres.as_secs_f64() * 1000.0,
            );
        }
        controller.request_redraw();
        self.controller = Some(controller);
        self.renderer = Some(renderer);
        self.start_time = Instant::now();
        self.last_frame = Instant::now();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(controller) = self.controller.as_ref() else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Resized(new_size) => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize(new_size.width, new_size.height);
                }
                controller.request_redraw();
            }
            WindowEvent::Moved(_) => {
                controller.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let (w, h) = controller.physical_size();
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize(w, h);
                }
                controller.request_redraw();
            }
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                controller.request_redraw();
            }
            WindowEvent::ThemeChanged(_) => {
                self.pending_appearance_change = true;
                controller.request_redraw();
            }
            WindowEvent::ModifiersChanged(new_mods) => {
                let st = new_mods.state();
                self.modifiers = Modifiers {
                    shift: st.shift_key(),
                    ctrl: st.control_key(),
                    alt: st.alt_key(),
                    super_key: st.super_key(),
                };
                self.app.on_modifiers(self.modifiers, controller);
            }
            WindowEvent::HoveredFile(path) => {
                self.app.on_file_drop(FileDropEvent::Hovered(path), controller);
                controller.request_redraw();
            }
            WindowEvent::DroppedFile(path) => {
                self.app.on_file_drop(FileDropEvent::Dropped(path), controller);
                controller.request_redraw();
            }
            WindowEvent::HoveredFileCancelled => {
                self.app.on_file_drop(FileDropEvent::Cancelled, controller);
                controller.request_redraw();
            }
            WindowEvent::Ime(ime) => match ime {
                Ime::Preedit(text, cursor) => {
                    self.app.on_ime(ImeEvent::Preedit(text, cursor), controller);
                    controller.request_redraw();
                }
                Ime::Commit(text) => {
                    self.app.on_ime(ImeEvent::Commit(text), controller);
                    controller.request_redraw();
                }
                _ => {}
            },
            WindowEvent::CursorMoved { position, .. } => {
                let scale = controller.scale_factor().max(1.0);
                self.cursor = Point::new(position.x as f32 / scale, position.y as f32 / scale);
                self.app
                    .on_pointer(PointerEvent::Moved(self.cursor), controller);
                controller.request_redraw();
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = Point::new(-10000.0, -10000.0);
                self.app.on_pointer(PointerEvent::Left, controller);
                controller.request_redraw();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let btn = match button {
                    WinitButton::Left => MouseButton::Left,
                    WinitButton::Right => MouseButton::Right,
                    WinitButton::Middle => MouseButton::Middle,
                    WinitButton::Back => MouseButton::Other(4),
                    WinitButton::Forward => MouseButton::Other(5),
                    WinitButton::Other(id) => MouseButton::Other(id),
                };
                let ev = match state {
                    ElementState::Pressed => PointerEvent::Pressed {
                        button: btn,
                        position: self.cursor,
                    },
                    ElementState::Released => PointerEvent::Released {
                        button: btn,
                        position: self.cursor,
                    },
                };
                self.app.on_pointer(ev, controller);
                controller.request_redraw();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x * 24.0, y * 24.0),
                    MouseScrollDelta::PixelDelta(pos) => {
                        let scale = controller.scale_factor().max(1.0);
                        (pos.x as f32 / scale, pos.y as f32 / scale)
                    }
                };
                self.app.on_pointer(
                    PointerEvent::Wheel {
                        delta_x: dx,
                        delta_y: dy,
                    },
                    controller,
                );
                controller.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let state = match event.state {
                    ElementState::Pressed => KeyState::Pressed,
                    ElementState::Released => KeyState::Released,
                };
                let key = match event.physical_key {
                    PhysicalKey::Code(KeyCode::Numpad0) => Key::Numpad0,
                    PhysicalKey::Code(KeyCode::Numpad1) => Key::Numpad1,
                    PhysicalKey::Code(KeyCode::Numpad2) => Key::Numpad2,
                    PhysicalKey::Code(KeyCode::Numpad3) => Key::Numpad3,
                    PhysicalKey::Code(KeyCode::Numpad4) => Key::Numpad4,
                    PhysicalKey::Code(KeyCode::Numpad5) => Key::Numpad5,
                    PhysicalKey::Code(KeyCode::Numpad6) => Key::Numpad6,
                    PhysicalKey::Code(KeyCode::Numpad7) => Key::Numpad7,
                    PhysicalKey::Code(KeyCode::Numpad8) => Key::Numpad8,
                    PhysicalKey::Code(KeyCode::Numpad9) => Key::Numpad9,
                    _ => match event.logical_key {
                        WinitKey::Named(NamedKey::Escape) => Key::Escape,
                        WinitKey::Named(NamedKey::Enter) => Key::Enter,
                        WinitKey::Named(NamedKey::Space) => Key::Space,
                        WinitKey::Named(NamedKey::Tab) => Key::Tab,
                        WinitKey::Named(NamedKey::Backspace) => Key::Backspace,
                        WinitKey::Named(NamedKey::Delete) => Key::Delete,
                        WinitKey::Named(NamedKey::Home) => Key::Home,
                        WinitKey::Named(NamedKey::End) => Key::End,
                        WinitKey::Named(NamedKey::ArrowUp) => Key::ArrowUp,
                        WinitKey::Named(NamedKey::ArrowDown) => Key::ArrowDown,
                        WinitKey::Named(NamedKey::ArrowLeft) => Key::ArrowLeft,
                        WinitKey::Named(NamedKey::ArrowRight) => Key::ArrowRight,
                        WinitKey::Named(NamedKey::F1) => Key::F(1),
                        WinitKey::Named(NamedKey::F2) => Key::F(2),
                        WinitKey::Named(NamedKey::F3) => Key::F(3),
                        WinitKey::Named(NamedKey::F4) => Key::F(4),
                        WinitKey::Named(NamedKey::F5) => Key::F(5),
                        WinitKey::Named(NamedKey::F6) => Key::F(6),
                        WinitKey::Named(NamedKey::F7) => Key::F(7),
                        WinitKey::Named(NamedKey::F8) => Key::F(8),
                        WinitKey::Named(NamedKey::F9) => Key::F(9),
                        WinitKey::Named(NamedKey::F10) => Key::F(10),
                        WinitKey::Named(NamedKey::F11) => Key::F(11),
                        WinitKey::Named(NamedKey::F12) => Key::F(12),
                        WinitKey::Character(s) => Key::Character(s.to_string()),
                        _ => Key::Unknown,
                    },
                };
                self.app.on_key(key, state, controller);
                controller.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32().clamp(0.0, 0.1);
                self.last_frame = now;
                let time = (now - self.start_time).as_secs_f32();

                let app_ver = controller.appearance_version();
                let mut appearance_changed = self.pending_appearance_change;
                self.pending_appearance_change = false;
                if app_ver != self.last_appearance_ver {
                    self.last_appearance_ver = app_ver;
                    appearance_changed = true;
                }
                if appearance_changed {
                    let next_app = controller.system_appearance();
                    if next_app != self.system_appearance {
                        self.system_appearance = next_app;
                    } else {
                        appearance_changed = false;
                    }
                }

                let mut ctx = FrameContext {
                    window: controller,
                    size: controller.logical_size(),
                    scale: controller.scale_factor().max(1.0),
                    dt,
                    time,
                    cursor: self.cursor,
                    modifiers: self.modifiers,
                    focused: self.focused,
                    maximized: controller.is_maximized(),
                    system_appearance: self.system_appearance,
                    system_appearance_changed: appearance_changed,
                    should_close: false,
                    radial_transition_request: None,
                };

                if let Some(renderer) = self.renderer.as_mut() {
                    // Sync surface alpha mode if backdrop was toggled at runtime.
                    renderer.set_transparent(controller.needs_transparent_surface());

                    self.continuous_redraw =
                        self.app.update_with_measurer(&mut ctx, &renderer.fonts);

                    if ctx.should_close {
                        event_loop.exit();
                        return;
                    }

                    // If the app requested a radial theme transition, snapshot the previous frame
                    // right before clearing `self.draw_list` for the new frame.
                    if let Some((origin, dur)) = ctx.radial_transition_request.take() {
                        if !self.draw_list.is_empty() {
                            renderer.begin_radial_transition(
                                &self.draw_list,
                                origin,
                                dur,
                                ctx.time,
                                ctx.scale,
                            );
                        }
                    }

                    let radial_anim = renderer.step_radial_transition(ctx.dt);
                    self.continuous_redraw |= radial_anim;

                    self.app.pre_render(&ctx, renderer);
                    let phys = renderer.surface_size();
                    {
                        let mut painter = Painter::new(
                            &mut self.draw_list,
                            &mut renderer.fonts,
                            phys,
                            ctx.scale,
                            ctx.cursor,
                            ctx.time,
                        );
                        self.app.render(&ctx, &mut painter);
                    }
                    renderer.render(&self.draw_list, ctx.time, ctx.scale);
                }
            }
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: DeviceId,
        event: WinitDeviceEvent,
    ) {
        if !self.focused {
            return;
        }
        let Some(controller) = self.controller.as_ref() else {
            return;
        };
        if let WinitDeviceEvent::MouseMotion { delta: (dx, dy) } = event {
            self.app.on_device(
                DeviceEvent::MouseMotion {
                    delta_x: dx,
                    delta_y: dy,
                },
                controller,
            );
            controller.request_redraw();
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if self.continuous_redraw {
            if let Some(controller) = self.controller.as_ref() {
                controller.request_redraw();
            }
        }
    }
}

/// Launches a Tessera application with the given window configuration.
pub fn run<A: TesseraApp>(config: WindowConfig, app: A) {
    // Begin loading system fonts immediately on a background thread so font parsing
    // overlaps with EventLoop creation, Win32 window creation, and GPU initialization.
    let font_handle = Some(std::thread::spawn(FontAtlas::new));

    let event_loop = EventLoop::new().expect("Failed to create winit event loop");
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut runner = Runner {
        config,
        app,
        font_handle,
        controller: None,
        renderer: None,
        draw_list: DrawList::new(),
        start_time: Instant::now(),
        last_frame: Instant::now(),
        cursor: Point::new(-10000.0, -10000.0),
        modifiers: Modifiers::default(),
        focused: true,
        continuous_redraw: true,
        system_appearance: query_system_appearance(),
        last_appearance_ver: 0,
        pending_appearance_change: false,
    };

    event_loop
        .run_app(&mut runner)
        .expect("Tessera event loop exited with error");
}
