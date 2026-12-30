//! Window configuration options including Windows DWM chrome and border control.

use tessera_core::{Color, Size};
pub use tessera_core::{GpuAdapterMatch, GpuBackend, PresentMode};

/// How the OS window frame is constructed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChromeMode {
    /// Removes the native titlebar and border via `WM_NCCALCSIZE` while preserving
    /// native DWM drop shadow, Aero Snap, Win+Arrow snapping, and Snap Layouts.
    /// Tessera owns 100% of the visual border and titlebar.
    #[default]
    CustomBorderless,
    /// Standard OS window decorations.
    Native,
    /// Fully undecorated transparent window with no OS chrome or DWM frame
    /// (ideal for floating HUDs, overlays, and custom-shaped windows).
    RawFrameless,
}

/// Windows 11 DWM corner rounding preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowCorners {
    Default,
    Square,
    #[default]
    Round,
    RoundSmall,
}

impl WindowCorners {
    /// Returns the exact logical corner radius (in logical pixels) matching Windows 11 DWM
    /// clipping geometry. Always returns `0.0` when `maximized` is `true`.
    #[inline]
    pub fn logical_radius(self, maximized: bool) -> f32 {
        if maximized {
            return 0.0;
        }
        match self {
            WindowCorners::Default | WindowCorners::Round => 8.0,
            WindowCorners::RoundSmall => 4.0,
            WindowCorners::Square => 0.0,
        }
    }
}

/// Windows 11 DWM system backdrop material (`DWMWA_SYSTEMBACKDROP_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SystemBackdrop {
    #[default]
    None,
    Mica,
    Acrylic,
    MicaAlt,
}

/// Controls the Windows 11 1px native DWM window border (`DWMWA_BORDER_COLOR`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum NativeBorder {
    /// Hides the native OS border completely (`DWMWA_COLOR_NONE`) so Tessera draws the border.
    #[default]
    Hidden,
    /// Lets Windows choose the border color.
    SystemDefault,
    /// Sets a specific RGB color on the native DWM border.
    Color(Color),
}

#[derive(Debug, Clone)]
pub struct WindowConfig {
    pub title: String,
    pub size: Size,
    pub min_size: Option<Size>,
    pub chrome: ChromeMode,
    pub corners: WindowCorners,
    pub backdrop: SystemBackdrop,
    pub native_border: NativeBorder,
    pub dark_mode: bool,
    pub transparent: bool,
    pub resizable: bool,
    pub backend: GpuBackend,
    pub present_mode: PresentMode,
    pub adapter_match: GpuAdapterMatch,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "Tessera App".to_string(),
            size: Size::new(1120.0, 720.0),
            min_size: Some(Size::new(480.0, 320.0)),
            chrome: ChromeMode::CustomBorderless,
            corners: WindowCorners::Round,
            backdrop: SystemBackdrop::None,
            native_border: NativeBorder::Hidden,
            dark_mode: true,
            transparent: false,
            resizable: true,
            backend: GpuBackend::Auto,
            present_mode: PresentMode::AutoVsync,
            adapter_match: GpuAdapterMatch::Auto,
        }
    }
}

impl WindowConfig {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Default::default()
        }
    }

    pub fn with_size(mut self, width: f32, height: f32) -> Self {
        self.size = Size::new(width, height);
        self
    }

    pub fn with_min_size(mut self, width: f32, height: f32) -> Self {
        self.min_size = Some(Size::new(width, height));
        self
    }

    pub fn with_chrome(mut self, chrome: ChromeMode) -> Self {
        self.chrome = chrome;
        self
    }

    pub fn with_corners(mut self, corners: WindowCorners) -> Self {
        self.corners = corners;
        self
    }

    pub fn with_backdrop(mut self, backdrop: SystemBackdrop) -> Self {
        self.backdrop = backdrop;
        self
    }

    pub fn with_native_border(mut self, native_border: NativeBorder) -> Self {
        self.native_border = native_border;
        self
    }

    pub fn with_dark_mode(mut self, dark_mode: bool) -> Self {
        self.dark_mode = dark_mode;
        self
    }

    pub fn with_transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }

    pub fn with_backend(mut self, backend: GpuBackend) -> Self {
        self.backend = backend;
        self
    }

    pub fn with_present_mode(mut self, present_mode: PresentMode) -> Self {
        self.present_mode = present_mode;
        self
    }

    pub fn with_adapter_match(mut self, adapter_match: GpuAdapterMatch) -> Self {
        self.adapter_match = adapter_match;
        self
    }

    pub fn with_adapter_luid(mut self, luid: [u8; 8]) -> Self {
        self.adapter_match = GpuAdapterMatch::Luid(luid);
        self
    }

    pub fn with_adapter_uuid(mut self, uuid: [u8; 16]) -> Self {
        self.adapter_match = GpuAdapterMatch::Uuid(uuid);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::{GpuBackend, PresentMode, WindowConfig, WindowCorners};

    #[test]
    fn logical_radius_matches_win11_dwm_and_forces_square_when_snapped_or_maximized() {
        assert_eq!(WindowCorners::Round.logical_radius(false), 8.0);
        assert_eq!(WindowCorners::RoundSmall.logical_radius(false), 4.0);
        assert_eq!(WindowCorners::Square.logical_radius(false), 0.0);

        // Maximized or Aero-snapped windows MUST always use 0.0 square corners
        assert_eq!(WindowCorners::Round.logical_radius(true), 0.0);
        assert_eq!(WindowCorners::RoundSmall.logical_radius(true), 0.0);
        assert_eq!(WindowCorners::Default.logical_radius(true), 0.0);
    }

    #[test]
    fn backend_and_present_mode_defaults_and_builders() {
        let cfg = WindowConfig::default();
        assert_eq!(cfg.backend, GpuBackend::Auto);
        assert_eq!(cfg.present_mode, PresentMode::AutoVsync);

        let custom = WindowConfig::new("Viewport")
            .with_backend(GpuBackend::Vulkan)
            .with_present_mode(PresentMode::Mailbox);
        assert_eq!(custom.backend, GpuBackend::Vulkan);
        assert_eq!(custom.present_mode, PresentMode::Mailbox);
    }
}
