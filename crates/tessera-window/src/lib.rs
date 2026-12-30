//! Windows-first full-control windowing layer for Tessera.
//!
//! Provides unrestricted control over window chrome: frameless DWM shadow windows,
//! custom resize borders, custom drag regions, Windows 11 rounded corners,
//! native border hiding/coloring, and Mica/Acrylic system backdrops.

pub mod config;
pub mod dialog;
#[cfg(windows)]
pub mod win32;

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, RwLock};
#[cfg(not(windows))]
use tessera_core::MemoryClipboard;
use tessera_core::{
    ClipboardProvider, Color, CursorIcon, HitTestRegion, PlatformWindow, Point, Size,
};
pub use tessera_core::{CursorGrabMode, GpuAdapterMatch, GpuBackend, PresentMode};
use winit::window::{CursorGrabMode as WinitGrabMode, CursorIcon as WinitCursor, Window};
pub use winit::window::ResizeDirection;

pub use config::{ChromeMode, NativeBorder, SystemBackdrop, WindowConfig, WindowCorners};
pub use dialog::{open_file_dialog, pick_folder_dialog, save_file_dialog, FileFilter};

/// Snapshot of the operating system's accent color and light/dark preference.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SystemAppearance {
    pub accent: Color,
    pub is_dark: bool,
}

impl Default for SystemAppearance {
    fn default() -> Self {
        Self {
            accent: Color::hex(0x5B6BBF),
            is_dark: false,
        }
    }
}

/// Queries the current OS accent color and light/dark preference (live on Windows 10/11).
pub fn query_system_appearance() -> SystemAppearance {
    #[cfg(windows)]
    {
        win32::query_system_appearance()
    }
    #[cfg(not(windows))]
    {
        SystemAppearance::default()
    }
}

/// Callback invoked on every `WM_NCHITTEST` to classify points inside the window.
///
/// Arguments: `(logical_cursor_pos, logical_window_size, is_maximized)`.
pub type HitTestCallback = Arc<dyn Fn(Point, Size, bool) -> HitTestRegion + Send + Sync>;

/// Runtime controller for mutating window chrome, borders, DWM attributes, and state.
#[derive(Clone)]
pub struct WindowController {
    window: Arc<Window>,
    hit_test: Arc<RwLock<HitTestCallback>>,
    chrome_mode: ChromeMode,
    corners: Arc<AtomicU8>,
    last_cursor: Arc<AtomicU8>,
    needs_transparent: Arc<AtomicBool>,
    appearance_version: Arc<AtomicU64>,
}

fn corners_to_u8(c: WindowCorners) -> u8 {
    match c {
        WindowCorners::Default => 0,
        WindowCorners::Square => 1,
        WindowCorners::Round => 2,
        WindowCorners::RoundSmall => 3,
    }
}

fn u8_to_corners(v: u8) -> WindowCorners {
    match v {
        0 => WindowCorners::Default,
        1 => WindowCorners::Square,
        3 => WindowCorners::RoundSmall,
        _ => WindowCorners::Round,
    }
}

impl WindowController {
    pub fn new(window: Arc<Window>, config: &WindowConfig) -> Self {
        let default_cb: HitTestCallback = Arc::new(default_hit_test(7.0, 40.0));
        let hit_test = Arc::new(RwLock::new(default_cb));
        let initial_transparent = config.transparent
            || config.chrome == ChromeMode::RawFrameless
            || config.backdrop != SystemBackdrop::None;

        let appearance_version = Arc::new(AtomicU64::new(0));
        let controller = Self {
            window: window.clone(),
            hit_test: hit_test.clone(),
            chrome_mode: config.chrome,
            corners: Arc::new(AtomicU8::new(corners_to_u8(config.corners))),
            last_cursor: Arc::new(AtomicU8::new(0)),
            needs_transparent: Arc::new(AtomicBool::new(initial_transparent)),
            appearance_version: appearance_version.clone(),
        };

        #[cfg(windows)]
        {
            win32::attach_window(&window, config, hit_test, appearance_version);
        }

        controller
    }

    /// Returns the OS accent color and light/dark preference.
    pub fn system_appearance(&self) -> SystemAppearance {
        query_system_appearance()
    }

    /// Monotonically incremented whenever the OS emits a colorization or theme change event.
    pub fn appearance_version(&self) -> u64 {
        self.appearance_version.load(Ordering::Relaxed)
    }

    pub fn raw_window(&self) -> &Arc<Window> {
        &self.window
    }

    /// Replaces the non-client hit-test callback at runtime.
    ///
    /// Gives full control over resize borders, caption drag regions, and caption buttons.
    ///
    /// Only active when [`ChromeMode::CustomBorderless`] is selected; in
    /// [`ChromeMode::Native`] and [`ChromeMode::RawFrameless`] modes the Win32
    /// `WM_NCHITTEST` subclass is not installed, so this call is a no-op (and emits
    /// a warning in debug builds). For [`ChromeMode::RawFrameless`] windows, use
    /// [`Self::drag_window`] and [`Self::drag_resize_window`] instead.
    pub fn set_hit_test(&self, callback: impl Fn(Point, Size, bool) -> HitTestRegion + Send + Sync + 'static) {
        if self.chrome_mode != ChromeMode::CustomBorderless {
            #[cfg(debug_assertions)]
            eprintln!(
                "[tessera-window] warning: set_hit_test() ignored because chrome_mode is {:?} (only active in ChromeMode::CustomBorderless). Use drag_window()/drag_resize_window() for RawFrameless windows.",
                self.chrome_mode
            );
            return;
        }
        if let Ok(mut guard) = self.hit_test.write() {
            *guard = Arc::new(callback);
        }
    }

    /// Sets Windows 11 DWM rounded corner preference.
    pub fn set_corners(&self, corners: WindowCorners) {
        self.corners.store(corners_to_u8(corners), Ordering::Relaxed);
        #[cfg(windows)]
        win32::set_window_corners(&self.window, corners);
    }

    /// Returns the currently configured `WindowCorners` preference.
    pub fn corners(&self) -> WindowCorners {
        u8_to_corners(self.corners.load(Ordering::Relaxed))
    }

    /// Returns `true` when the OS window has square corners because it is maximized or
    /// Aero-snapped / docked to a screen edge on Windows 11.
    pub fn is_snapped_or_maximized(&self) -> bool {
        #[cfg(windows)]
        {
            win32::is_window_snapped_or_maximized(&self.window)
        }
        #[cfg(not(windows))]
        {
            self.window.is_maximized()
        }
    }

    /// Returns the exact logical corner radius (`8.0`, `4.0`, or `0.0`) matching the OS window's
    /// live corner clip — automatically `0.0` when maximized or Aero-snapped/docked.
    pub fn effective_corner_radius(&self) -> f32 {
        self.corners().logical_radius(self.is_snapped_or_maximized())
    }

    /// Sets Windows 11 system backdrop (None, Mica, Acrylic, MicaAlt).
    pub fn set_backdrop(&self, backdrop: SystemBackdrop) {
        self.needs_transparent.store(
            backdrop != SystemBackdrop::None || self.chrome_mode == ChromeMode::RawFrameless,
            Ordering::Relaxed,
        );
        #[cfg(windows)]
        win32::set_system_backdrop(&self.window, backdrop, self.chrome_mode);
    }

    /// Returns `true` when the active backdrop or chrome mode requires a transparent swapchain.
    pub fn needs_transparent_surface(&self) -> bool {
        self.needs_transparent.load(Ordering::Relaxed)
    }

    /// Updates the OS mouse cursor icon (deduplicated to avoid redundant Win32 calls).
    pub fn set_cursor(&self, cursor: CursorIcon) {
        let code = match cursor {
            CursorIcon::Default => 0,
            CursorIcon::Pointer => 1,
            CursorIcon::Text => 2,
            CursorIcon::Grab => 3,
            CursorIcon::Grabbing => 4,
            CursorIcon::EwResize => 5,
            CursorIcon::NsResize => 6,
            CursorIcon::NotAllowed => 7,
            CursorIcon::Crosshair => 8,
        };
        if self.last_cursor.swap(code, Ordering::Relaxed) == code {
            return;
        }
        let winit_cursor = match cursor {
            CursorIcon::Default => WinitCursor::Default,
            CursorIcon::Pointer => WinitCursor::Pointer,
            CursorIcon::Text => WinitCursor::Text,
            CursorIcon::Grab => WinitCursor::Grab,
            CursorIcon::Grabbing => WinitCursor::Grabbing,
            CursorIcon::EwResize => WinitCursor::EwResize,
            CursorIcon::NsResize => WinitCursor::NsResize,
            CursorIcon::NotAllowed => WinitCursor::NotAllowed,
            CursorIcon::Crosshair => WinitCursor::Crosshair,
        };
        self.window.set_cursor(winit_cursor);
    }

    /// Alias for [`Self::set_cursor`] matching studio/DCC naming conventions.
    pub fn set_cursor_icon(&self, cursor: CursorIcon) {
        self.set_cursor(cursor);
    }

    /// Confines or locks the OS cursor inside the window (for infinite 3D orbit/fly/drag).
    pub fn set_cursor_grab(&self, mode: CursorGrabMode) -> Result<(), String> {
        let winit_mode = match mode {
            CursorGrabMode::None => WinitGrabMode::None,
            CursorGrabMode::Confined => WinitGrabMode::Confined,
            CursorGrabMode::Locked => WinitGrabMode::Locked,
        };
        self.window
            .set_cursor_grab(winit_mode)
            .map_err(|e| e.to_string())
    }

    /// Shows or hides the OS mouse cursor over the window.
    pub fn set_cursor_visible(&self, visible: bool) {
        self.window.set_cursor_visible(visible);
    }

    /// Controls the Windows 11 1px native DWM border (`Hidden`, `SystemDefault`, or custom `Color`).
    pub fn set_native_border(&self, border: NativeBorder) {
        #[cfg(windows)]
        win32::set_native_border(&self.window, border);
    }

    /// Toggles Windows immersive dark mode attribute (affects system menu & Mica/Acrylic tint).
    pub fn set_dark_mode(&self, dark: bool) {
        #[cfg(windows)]
        win32::set_dark_mode(&self.window, dark);
    }

    pub fn minimize(&self) {
        self.window.set_minimized(true);
    }

    pub fn is_maximized(&self) -> bool {
        self.window.is_maximized()
    }

    pub fn set_maximized(&self, maximized: bool) {
        self.window.set_maximized(maximized);
    }

    pub fn toggle_maximize(&self) {
        let next = !self.window.is_maximized();
        self.window.set_maximized(next);
    }

    /// Initiates an OS-managed window move (drag) starting at the current cursor position.
    ///
    /// Useful for dragging [`ChromeMode::RawFrameless`] HUD/overlay windows without
    /// installing a Win32 `WM_NCHITTEST` subclass.
    pub fn drag_window(&self) -> Result<(), String> {
        self.window.drag_window().map_err(|e| e.to_string())
    }

    /// Initiates an OS-managed window resize in the given edge/corner `direction`.
    ///
    /// Useful for resizing [`ChromeMode::RawFrameless`] HUD/overlay windows without
    /// installing a Win32 `WM_NCHITTEST` subclass.
    pub fn drag_resize_window(&self, direction: ResizeDirection) -> Result<(), String> {
        self.window
            .drag_resize_window(direction)
            .map_err(|e| e.to_string())
    }

    pub fn start_drag(&self) {
        let _ = self.drag_window();
    }

    pub fn set_title(&self, title: &str) {
        self.window.set_title(title);
    }

    pub fn scale_factor(&self) -> f32 {
        self.window.scale_factor() as f32
    }

    pub fn physical_size(&self) -> (u32, u32) {
        let s = self.window.inner_size();
        (s.width, s.height)
    }

    pub fn logical_size(&self) -> Size {
        let s = self.window.inner_size();
        let scale = self.scale_factor().max(1.0);
        Size::new(s.width as f32 / scale, s.height as f32 / scale)
    }

    pub fn request_redraw(&self) {
        self.window.request_redraw();
    }

    pub fn chrome_mode(&self) -> ChromeMode {
        self.chrome_mode
    }

    /// Spawns a secondary/tear-off child window (e.g., for Shader Node Editor, UV Canvas, or
    /// Animation Timeline on a second monitor) using the provided `ActiveEventLoop`.
    pub fn spawn_child_window(
        &self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        config: &WindowConfig,
    ) -> Result<WindowController, String> {
        let mut attrs = winit::window::Window::default_attributes()
            .with_title(&config.title)
            .with_inner_size(winit::dpi::LogicalSize::new(
                config.size.width,
                config.size.height,
            ))
            .with_resizable(config.resizable)
            .with_transparent(
                config.transparent
                    || config.chrome == ChromeMode::RawFrameless
                    || config.backdrop != SystemBackdrop::None,
            )
            .with_decorations(config.chrome != ChromeMode::RawFrameless);
        if let Some(min) = config.min_size {
            attrs = attrs.with_min_inner_size(winit::dpi::LogicalSize::new(min.width, min.height));
        }
        let child = event_loop.create_window(attrs).map_err(|e| e.to_string())?;
        Ok(WindowController::new(Arc::new(child), config))
    }
}

/// Convenience helper: reads UTF-8 text from the OS clipboard.
pub fn clipboard_get_text() -> Option<String> {
    SystemClipboard::new().get_text()
}

/// Convenience helper: writes UTF-8 text to the OS clipboard.
pub fn clipboard_set_text(text: &str) {
    SystemClipboard::new().set_text(text);
}

/// Helper hit-test function for standard resize edges + top caption bar.
pub fn default_hit_test(resize_grip: f32, titlebar_height: f32) -> impl Fn(Point, Size, bool) -> HitTestRegion + Send + Sync {
    move |pos: Point, size: Size, is_maximized: bool| {
        if !is_maximized {
            let left = pos.x < resize_grip;
            let right = pos.x >= size.width - resize_grip;
            let top = pos.y < resize_grip;
            let bottom = pos.y >= size.height - resize_grip;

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

        if pos.y < titlebar_height {
            HitTestRegion::Caption
        } else {
            HitTestRegion::Client
        }
    }
}

/// OS clipboard provider backed by Win32 `CF_UNICODETEXT` on Windows and an
/// in-memory fallback on other platforms.
#[derive(Default)]
pub struct SystemClipboard {
    #[cfg(not(windows))]
    fallback: MemoryClipboard,
}

impl SystemClipboard {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ClipboardProvider for SystemClipboard {
    fn get_text(&self) -> Option<String> {
        #[cfg(windows)]
        {
            win32::get_clipboard_text()
        }
        #[cfg(not(windows))]
        {
            self.fallback.get_text()
        }
    }

    fn set_text(&self, text: &str) {
        #[cfg(windows)]
        {
            win32::set_clipboard_text(text);
        }
        #[cfg(not(windows))]
        {
            self.fallback.set_text(text);
        }
    }
}

/// Utility helper for checking custom border color.
pub fn border_color_option(color: Option<Color>) -> NativeBorder {
    match color {
        Some(c) => NativeBorder::Color(c),
        None => NativeBorder::Hidden,
    }
}

impl WindowController {
    /// Returns a platform-agnostic clipboard handle backed by the OS clipboard.
    pub fn clipboard(&self) -> Arc<dyn ClipboardProvider> {
        Arc::new(SystemClipboard::new())
    }
}

impl PlatformWindow for WindowController {
    fn set_cursor(&self, cursor: CursorIcon) {
        WindowController::set_cursor(self, cursor);
    }

    fn set_cursor_grab(&self, mode: CursorGrabMode) -> Result<(), String> {
        WindowController::set_cursor_grab(self, mode)
    }

    fn set_cursor_visible(&self, visible: bool) {
        WindowController::set_cursor_visible(self, visible);
    }

    fn set_title(&self, title: &str) {
        WindowController::set_title(self, title);
    }

    fn minimize(&self) {
        WindowController::minimize(self);
    }

    fn is_maximized(&self) -> bool {
        WindowController::is_maximized(self)
    }

    fn set_maximized(&self, maximized: bool) {
        WindowController::set_maximized(self, maximized);
    }

    fn toggle_maximize(&self) {
        WindowController::toggle_maximize(self);
    }

    fn start_drag(&self) {
        WindowController::start_drag(self);
    }

    fn scale_factor(&self) -> f32 {
        WindowController::scale_factor(self)
    }

    fn logical_size(&self) -> Size {
        WindowController::logical_size(self)
    }

    fn request_redraw(&self) {
        WindowController::request_redraw(self);
    }

    fn clipboard(&self) -> Arc<dyn ClipboardProvider> {
        WindowController::clipboard(self)
    }
}
