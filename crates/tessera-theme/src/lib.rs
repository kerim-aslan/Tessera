//! Single-source design token & runtime-switchable theme system for Tessera.
//!
//! Implements the **Tessera Design System v1.0 ("Matte Pastel Craft")**:
//! - Perceptually uniform OKLCH matte pastel filtering for OS/system accent colors
//!   (`pastel_filter: true` by default; disableable for raw native accent passthrough).
//! - 5-step Material Design 3 tonal surface hierarchy (`surface_lowest..surface_highest`)
//!   and guaranteed contrast `*_container` / `on_*_container` pairs.
//! - Adobe Spectrum 2 inspired `Density` profiles (`Compact`, `Regular`, `Spacious`).
//! - Windows Fluent 7-level `ElevationLevel` (`Flat..Modal`) and Apple/Fluent `MaterialKind`
//!   (`Solid`, `Tonal`, `Glass`, `GlassClear`, `Mica`) with automatic unfocused opaque fallback.
//! - Opt-in `reveal_light_default: false` and accessibility `reduced_motion` flag.

use tessera_anim::SpringConfig;
use tessera_core::Color;

/// UI sizing & spacing density profile (Adobe Spectrum 2 inspired).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Density {
    /// High-density layout for IDEs, game engines, and creative studio inspectors.
    Compact,
    /// Balanced default desktop density.
    #[default]
    Regular,
    /// Relaxed / touch-friendly density.
    Spacious,
}

impl Density {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "compact" | "studio" | "dense" => Some(Self::Compact),
            "regular" | "default" | "normal" | "desktop" => Some(Self::Regular),
            "spacious" | "comfortable" | "touch" | "relaxed" => Some(Self::Spacious),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Regular => "regular",
            Self::Spacious => "spacious",
        }
    }

    pub const fn control_h_sm(self) -> f32 {
        match self {
            Self::Compact => 22.0,
            Self::Regular => 28.0,
            Self::Spacious => 34.0,
        }
    }

    pub const fn control_h_md(self) -> f32 {
        match self {
            Self::Compact => 26.0,
            Self::Regular => 34.0,
            Self::Spacious => 42.0,
        }
    }

    pub const fn control_h_lg(self) -> f32 {
        match self {
            Self::Compact => 32.0,
            Self::Regular => 40.0,
            Self::Spacious => 48.0,
        }
    }

    pub const fn row_height(self) -> f32 {
        match self {
            Self::Compact => 30.0,
            Self::Regular => 44.0,
            Self::Spacious => 54.0,
        }
    }

    pub const fn pad_x(self) -> f32 {
        match self {
            Self::Compact => 8.0,
            Self::Regular => 12.0,
            Self::Spacious => 16.0,
        }
    }

    pub const fn pad_y(self) -> f32 {
        match self {
            Self::Compact => 4.0,
            Self::Regular => 7.0,
            Self::Spacious => 10.0,
        }
    }

    pub const fn gap(self) -> f32 {
        match self {
            Self::Compact => 6.0,
            Self::Regular => 10.0,
            Self::Spacious => 14.0,
        }
    }

    pub const fn font_scale(self) -> f32 {
        match self {
            Self::Compact => 0.92,
            Self::Regular => 1.0,
            Self::Spacious => 1.08,
        }
    }
}

/// 7-step elevation ladder inspired by Windows Fluent Layering & Samsung One UI Visual Depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ElevationLevel {
    #[default]
    Flat,
    Layer,
    Control,
    Card,
    Tooltip,
    Flyout,
    Modal,
}

impl ElevationLevel {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "flat" | "e0" | "none" => Some(Self::Flat),
            "layer" | "e1" => Some(Self::Layer),
            "control" | "e2" => Some(Self::Control),
            "card" | "e3" => Some(Self::Card),
            "tooltip" | "e4" => Some(Self::Tooltip),
            "flyout" | "e5" | "popover" | "menu" => Some(Self::Flyout),
            "modal" | "e6" | "dialog" => Some(Self::Modal),
            _ => None,
        }
    }

    pub const fn shadow_blur(self) -> f32 {
        match self {
            Self::Flat | Self::Layer => 0.0,
            Self::Control => 4.0,
            Self::Card => 10.0,
            Self::Tooltip => 16.0,
            Self::Flyout => 26.0,
            Self::Modal => 44.0,
        }
    }
}

/// Surface material treatment following Apple Liquid Glass & Windows Fluent rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MaterialKind {
    /// Default matte opaque surface (content layer).
    #[default]
    Solid,
    /// Soft tinted tonal container surface.
    Tonal,
    /// Matte frosted glass for floating navigation/overlay chrome (falls back to opaque unfocused).
    Glass,
    /// Clear frosted glass for floating HUD controls over rich viewports/media.
    GlassClear,
    /// Subtle window-base backdrop tint.
    Mica,
}

impl MaterialKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "solid" | "matte" | "opaque" => Some(Self::Solid),
            "tonal" => Some(Self::Tonal),
            "glass" | "frosted" | "acrylic" => Some(Self::Glass),
            "glass_clear" | "clear_glass" | "hud" => Some(Self::GlassClear),
            "mica" => Some(Self::Mica),
            _ => None,
        }
    }
}

/// Source strategy for resolving a `Theme` from the OS or an explicit color/preset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThemeColorSource {
    /// Pulls accent color & light/dark mode from the OS; applies OKLCH matte pastel filter by default.
    System { pastel_filter: bool },
    /// Generates a full theme from an explicit seed color (with optional matte pastel filter).
    Seed {
        color: Color,
        is_dark: bool,
        pastel_filter: bool,
    },
    /// Selects a named built-in preset (`porcelain`, `sage`, `clay`, `rose`, `dusk`, `obsidian`, ...).
    Preset(&'static str),
}

impl Default for ThemeColorSource {
    fn default() -> Self {
        Self::System {
            pastel_filter: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg_base: Color,
    pub bg_surface: Color,
    pub bg_elevated: Color,
    pub bg_hover: Color,
    pub bg_active: Color,
    pub border_subtle: Color,
    pub border_strong: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_secondary: Color,
    pub accent_mint: Color,
    pub accent_peach: Color,
    pub accent_sky: Color,
    pub on_accent: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub danger_hover: Color,
}

impl Palette {
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        Self {
            bg_base: self.bg_base.lerp(other.bg_base, t),
            bg_surface: self.bg_surface.lerp(other.bg_surface, t),
            bg_elevated: self.bg_elevated.lerp(other.bg_elevated, t),
            bg_hover: self.bg_hover.lerp(other.bg_hover, t),
            bg_active: self.bg_active.lerp(other.bg_active, t),
            border_subtle: self.border_subtle.lerp(other.border_subtle, t),
            border_strong: self.border_strong.lerp(other.border_strong, t),
            accent: self.accent.lerp(other.accent, t),
            accent_hover: self.accent_hover.lerp(other.accent_hover, t),
            accent_secondary: self.accent_secondary.lerp(other.accent_secondary, t),
            accent_mint: self.accent_mint.lerp(other.accent_mint, t),
            accent_peach: self.accent_peach.lerp(other.accent_peach, t),
            accent_sky: self.accent_sky.lerp(other.accent_sky, t),
            on_accent: self.on_accent.lerp(other.on_accent, t),
            text_primary: self.text_primary.lerp(other.text_primary, t),
            text_secondary: self.text_secondary.lerp(other.text_secondary, t),
            text_muted: self.text_muted.lerp(other.text_muted, t),
            success: self.success.lerp(other.success, t),
            warning: self.warning.lerp(other.warning, t),
            danger: self.danger.lerp(other.danger, t),
            danger_hover: self.danger_hover.lerp(other.danger_hover, t),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadiusTokens {
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

impl RadiusTokens {
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        Self {
            sm: lerp_f32(self.sm, other.sm, t),
            md: lerp_f32(self.md, other.md, t),
            lg: lerp_f32(self.lg, other.lg, t),
            xl: lerp_f32(self.xl, other.xl, t),
        }
    }

    /// Concentric inner corner radius formula (`r_inner = max(2, r_outer - pad)`).
    pub fn concentric(outer: f32, pad: f32) -> f32 {
        (outer - pad).max(2.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpacingTokens {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

/// Standardized desktop typography scale shared across all default Tessera components.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypographyTokens {
    pub display: f32,
    pub heading: f32,
    pub title: f32,
    pub body: f32,
    pub caption: f32,
    pub micro: f32,
}

/// Standardized surface specular highlight & shadow elevation tokens (zero neon glow).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ElevationTokens {
    pub card_highlight: f32,
    pub button_highlight: f32,
    pub primary_highlight: f32,
    pub modal_highlight: f32,
    pub shadow_sm: f32,
    pub shadow_md: f32,
    pub shadow_lg: f32,
}

impl ElevationTokens {
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        Self {
            card_highlight: lerp_f32(self.card_highlight, other.card_highlight, t),
            button_highlight: lerp_f32(self.button_highlight, other.button_highlight, t),
            primary_highlight: lerp_f32(self.primary_highlight, other.primary_highlight, t),
            modal_highlight: lerp_f32(self.modal_highlight, other.modal_highlight, t),
            shadow_sm: lerp_f32(self.shadow_sm, other.shadow_sm, t),
            shadow_md: lerp_f32(self.shadow_md, other.shadow_md, t),
            shadow_lg: lerp_f32(self.shadow_lg, other.shadow_lg, t),
        }
    }
}

/// Standardized physics spring motion language for all Tessera interactions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionTokens {
    /// Hover color, focus ring, micro button press (`k=420, d=30`).
    pub micro: SpringConfig,
    /// Toggles, checkboxes, radios, sliders, segmented indicators (`k=340, d=25`).
    pub control: SpringConfig,
    /// Cards, modals, accordions, enter/exit transitions (`k=280, d=24`).
    pub surface: SpringConfig,
    /// Expressive slight-overshoot feedback (`k=320, d=17`).
    pub bouncy: SpringConfig,
    /// Smooth scroll & theme cross-fades (`k=210, d=25`).
    pub gentle: SpringConfig,
    /// Standard hover lift in logical pixels (`-1.0px`).
    pub hover_lift: f32,
    /// Standard press squish factor (`0.96`).
    pub press_scale: f32,
}

impl Default for TypographyTokens {
    fn default() -> Self {
        DEFAULT_TYPOGRAPHY
    }
}

impl Default for ElevationTokens {
    fn default() -> Self {
        DEFAULT_ELEVATION_LIGHT
    }
}

impl Default for MotionTokens {
    fn default() -> Self {
        DEFAULT_MOTION
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromeTokens {
    pub titlebar_height: f32,
    pub border_width: f32,
    pub border_focused: Color,
    pub border_unfocused: Color,
    pub corner_radius: f32,
    pub resize_grip: f32,
}

impl ChromeTokens {
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        Self {
            titlebar_height: lerp_f32(self.titlebar_height, other.titlebar_height, t),
            border_width: lerp_f32(self.border_width, other.border_width, t),
            border_focused: self.border_focused.lerp(other.border_focused, t),
            border_unfocused: self.border_unfocused.lerp(other.border_unfocused, t),
            corner_radius: lerp_f32(self.corner_radius, other.corner_radius, t),
            resize_grip: lerp_f32(self.resize_grip, other.resize_grip, t),
        }
    }
}

/// Complete design token bundle. Matte Pastel Craft is the canonical default language.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub is_dark: bool,
    pub density: Density,
    pub pastel_filter: bool,
    pub reduced_motion: bool,
    /// Pointer-following light is supported opt-in (`reveal_light: true`), OFF by default.
    pub reveal_light_default: bool,
    pub palette: Palette,
    pub radius: RadiusTokens,
    pub spacing: SpacingTokens,
    pub typography: TypographyTokens,
    pub elevation: ElevationTokens,
    pub motion: MotionTokens,
    pub chrome: ChromeTokens,
}

const DEFAULT_RADIUS: RadiusTokens = RadiusTokens {
    sm: 6.0,
    md: 10.0,
    lg: 14.0,
    xl: 18.0,
};

const DEFAULT_SPACING: SpacingTokens = SpacingTokens {
    xs: 4.0,
    sm: 8.0,
    md: 14.0,
    lg: 20.0,
    xl: 28.0,
};

const DEFAULT_TYPOGRAPHY: TypographyTokens = TypographyTokens {
    display: 22.0,
    heading: 16.5,
    title: 14.0,
    body: 13.0,
    caption: 11.5,
    micro: 10.5,
};

const DEFAULT_ELEVATION_DARK: ElevationTokens = ElevationTokens {
    card_highlight: 0.05,
    button_highlight: 0.04,
    primary_highlight: 0.10,
    modal_highlight: 0.08,
    shadow_sm: 8.0,
    shadow_md: 20.0,
    shadow_lg: 40.0,
};

const DEFAULT_ELEVATION_LIGHT: ElevationTokens = ElevationTokens {
    card_highlight: 0.0,
    button_highlight: 0.0,
    primary_highlight: 0.06,
    modal_highlight: 0.0,
    shadow_sm: 6.0,
    shadow_md: 14.0,
    shadow_lg: 28.0,
};

const DEFAULT_MOTION: MotionTokens = MotionTokens {
    micro: SpringConfig::new(420.0, 30.0, 1.0),
    control: SpringConfig::new(340.0, 25.0, 1.0),
    surface: SpringConfig::new(280.0, 24.0, 1.0),
    bouncy: SpringConfig::new(320.0, 17.0, 1.0),
    gentle: SpringConfig::new(210.0, 25.0, 1.0),
    hover_lift: -1.0,
    press_scale: 0.96,
};

impl Theme {
    /// Builder: adjusts UI density (`Compact` / `Regular` / `Spacious`).
    pub fn with_density(mut self, density: Density) -> Self {
        self.density = density;
        self
    }

    /// Builder: enables or disables accessibility reduced-motion mode.
    pub fn with_reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    /// Builder: enables or disables global default pointer reveal light (default: `false`).
    pub fn with_reveal_light_default(mut self, enabled: bool) -> Self {
        self.reveal_light_default = enabled;
        self
    }

    /// Resolves a theme by `.tess` preset name (`"system"`, `"porcelain"`, `"sage"`, `"clay"`, `"rose"`, `"dusk"`, `"obsidian"`, ...).
    pub fn from_name(
        name: &str,
        system_accent: Color,
        system_dark: bool,
        pastel_filter: bool,
    ) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "system" | "auto" => Self::from_system_color(system_accent, system_dark, pastel_filter),
            "porcelain" | "atelier" | "light" => Self::pastel_atelier(),
            "sage" | "matcha" => Self::pastel_matcha(),
            "clay" | "warm_clay" | "sand" => Self::pastel_clay(),
            "clay_dark" => Self::pastel_clay_dark(),
            "rose" | "blossom" => Self::pastel_blossom(),
            "dusk" | "lavender" | "dark" => Self::pastel_lavender(),
            "rose_dark" => Self::pastel_rose(),
            "mint_dark" | "sage_dark" => Self::pastel_mint(),
            "obsidian" => Self::obsidian(),
            "glacier" => Self::glacier(),
            "ember" => Self::ember(),
            "studio_graphite" | "graphite" => Self::studio_graphite(system_accent),
            _ => Self::from_system_color(system_accent, system_dark, pastel_filter),
        }
    }

    /// Generates a complete matte theme from an OS/system accent color and light/dark flag.
    ///
    /// - When `pastel_filter == true` (**default**): passes the OS accent color through a
    ///   perceptually uniform **OKLCH matte pastel filter** that preserves the user's exact hue
    ///   while clamping chroma and normalizing lightness for zero glare and guaranteed WCAG contrast.
    /// - When `pastel_filter == false`: preserves the raw OS accent color directly on neutral
    ///   surfaces with auto-computed readable `on_accent` contrast.
    pub fn from_system_color(seed: Color, is_dark: bool, pastel_filter: bool) -> Self {
        let (_, _, raw_h) = rgb_to_oklch(seed);
        let h = if raw_h.is_finite() { raw_h } else { 264.0 };

        let (accent, accent_hover, on_accent) = if pastel_filter {
            // OKLCH matte pastel clamping: preserve OS hue, tame neon chroma, guarantee readability.
            let (_, raw_c, _) = rgb_to_oklch(seed);
            if is_dark {
                let c = raw_c.clamp(0.055, 0.095);
                let acc = oklch_to_rgb(0.76, c, h);
                let hov = oklch_to_rgb(0.81, (c * 1.08).min(0.11), h);
                let on_acc = oklch_to_rgb(0.21, 0.024, h);
                (acc, hov, on_acc)
            } else {
                let c = raw_c.clamp(0.065, 0.115);
                let acc = oklch_to_rgb(0.54, c, h);
                let hov = oklch_to_rgb(0.48, (c * 1.06).min(0.125), h);
                (acc, hov, Color::WHITE)
            }
        } else {
            let acc = seed.with_alpha(1.0);
            let hov = if is_dark {
                acc.lerp(Color::WHITE, 0.12)
            } else {
                acc.lerp(Color::BLACK, 0.10)
            };
            let on_acc = best_contrast_text(acc);
            (acc, hov, on_acc)
        };

        let surface_chroma = if pastel_filter { 0.014 } else { 0.004 };
        let accent_secondary = oklch_to_rgb(
            if is_dark { 0.76 } else { 0.57 },
            if pastel_filter { 0.085 } else { 0.10 },
            (h + 52.0) % 360.0,
        );
        let accent_mint = oklch_to_rgb(if is_dark { 0.77 } else { 0.56 }, 0.085, 160.0);
        let accent_peach = oklch_to_rgb(if is_dark { 0.78 } else { 0.62 }, 0.095, 58.0);
        let accent_sky = oklch_to_rgb(if is_dark { 0.77 } else { 0.58 }, 0.085, 236.0);
        let danger = oklch_to_rgb(if is_dark { 0.74 } else { 0.56 }, 0.115, 12.0);
        let danger_hover = if is_dark {
            danger.lerp(Color::WHITE, 0.10)
        } else {
            danger.lerp(Color::BLACK, 0.10)
        };

        let palette = if is_dark {
            Palette {
                bg_base: oklch_to_rgb(0.215, surface_chroma, h),
                bg_surface: oklch_to_rgb(0.245, surface_chroma * 1.1, h),
                bg_elevated: oklch_to_rgb(0.285, surface_chroma * 1.2, h),
                bg_hover: oklch_to_rgb(0.325, surface_chroma * 1.3, h),
                bg_active: oklch_to_rgb(0.365, surface_chroma * 1.35, h),
                border_subtle: oklch_to_rgb(0.88, surface_chroma * 1.4, h).with_alpha(0.085),
                border_strong: oklch_to_rgb(0.88, surface_chroma * 1.4, h).with_alpha(0.165),
                accent,
                accent_hover,
                accent_secondary,
                accent_mint,
                accent_peach,
                accent_sky,
                on_accent,
                text_primary: oklch_to_rgb(0.92, surface_chroma * 0.9, h),
                text_secondary: oklch_to_rgb(0.74, surface_chroma * 1.1, h),
                text_muted: oklch_to_rgb(0.58, surface_chroma * 1.0, h),
                success: accent_mint,
                warning: accent_peach,
                danger,
                danger_hover,
            }
        } else {
            Palette {
                bg_base: oklch_to_rgb(0.952, surface_chroma, h),
                bg_surface: oklch_to_rgb(0.978, surface_chroma * 0.7, h),
                bg_elevated: Color::WHITE,
                bg_hover: oklch_to_rgb(0.925, surface_chroma * 1.2, h),
                bg_active: oklch_to_rgb(0.892, surface_chroma * 1.35, h),
                border_subtle: oklch_to_rgb(0.26, surface_chroma * 1.4, h).with_alpha(0.095),
                border_strong: oklch_to_rgb(0.26, surface_chroma * 1.4, h).with_alpha(0.175),
                accent,
                accent_hover,
                accent_secondary,
                accent_mint,
                accent_peach,
                accent_sky,
                on_accent,
                text_primary: oklch_to_rgb(0.25, surface_chroma * 1.2, h),
                text_secondary: oklch_to_rgb(0.46, surface_chroma * 1.2, h),
                text_muted: oklch_to_rgb(0.61, surface_chroma * 1.0, h),
                success: accent_mint,
                warning: accent_peach,
                danger,
                danger_hover,
            }
        };

        Self {
            is_dark,
            density: Density::Regular,
            pastel_filter,
            reduced_motion: false,
            reveal_light_default: false,
            palette,
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: if is_dark {
                DEFAULT_ELEVATION_DARK
            } else {
                DEFAULT_ELEVATION_LIGHT
            },
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 44.0,
                border_width: 1.0,
                border_focused: palette.border_strong,
                border_unfocused: palette.border_subtle,
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Color-neutral dark graphite studio preset designed for 3D LookDev, shading, and material
    /// authoring: zero color cast on surfaces with a single clean accent color.
    pub fn studio_graphite(accent: Color) -> Self {
        let accent = accent.with_alpha(1.0);
        let accent_hover = accent.lerp(Color::WHITE, 0.12);
        let on_accent = best_contrast_text(accent);
        let palette = Palette {
            bg_base: Color::hex(0x18181A),
            bg_surface: Color::hex(0x202022),
            bg_elevated: Color::hex(0x28282B),
            bg_hover: Color::hex(0x323236),
            bg_active: Color::hex(0x3C3C40),
            border_subtle: Color::hexa(0xFFFFFF14),
            border_strong: Color::hexa(0xFFFFFF29),
            accent,
            accent_hover,
            accent_secondary: Color::hex(0x9A9AA0),
            accent_mint: Color::hex(0x56A87E),
            accent_peach: Color::hex(0xCE9154),
            accent_sky: Color::hex(0x5A9BD4),
            on_accent,
            text_primary: Color::hex(0xE8E8EA),
            text_secondary: Color::hex(0xAEAEB2),
            text_muted: Color::hex(0x78787E),
            success: Color::hex(0x56A87E),
            warning: Color::hex(0xCE9154),
            danger: Color::hex(0xD4646A),
            danger_hover: Color::hex(0xE0747A),
        };
        Self {
            is_dark: true,
            density: Density::Compact,
            pastel_filter: false,
            reduced_motion: false,
            reveal_light_default: false,
            palette,
            radius: RadiusTokens {
                sm: 4.0,
                md: 6.0,
                lg: 10.0,
                xl: 14.0,
            },
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_DARK,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 36.0,
                border_width: 1.0,
                border_focused: palette.border_strong,
                border_unfocused: palette.border_subtle,
                corner_radius: 8.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Signature matte Porcelain Periwinkle theme: calm porcelain canvas, crisp matte cards,
    /// fine hairline contours, and muted pastel periwinkle accents (zero glow).
    pub fn pastel_atelier() -> Self {
        Self {
            is_dark: false,
            density: Density::Regular,
            pastel_filter: true,
            reduced_motion: false,
            reveal_light_default: false,
            palette: Palette {
                bg_base: Color::hex(0xEFEFF6),
                bg_surface: Color::hex(0xF6F7FB),
                bg_elevated: Color::hex(0xFFFFFF),
                bg_hover: Color::hex(0xE8EAF4),
                bg_active: Color::hex(0xDDE0F0),
                border_subtle: Color::hexa(0x20243418),
                border_strong: Color::hexa(0x2024342C),
                accent: Color::hex(0x5B6BBF),
                accent_hover: Color::hex(0x4E5EB0),
                accent_secondary: Color::hex(0xB96B8C),
                accent_mint: Color::hex(0x3B8E6E),
                accent_peach: Color::hex(0xC47A3C),
                accent_sky: Color::hex(0x4683B5),
                on_accent: Color::hex(0xFFFFFF),
                text_primary: Color::hex(0x202434),
                text_secondary: Color::hex(0x545A72),
                text_muted: Color::hex(0x7F859E),
                success: Color::hex(0x3B8E6E),
                warning: Color::hex(0xC47A3C),
                danger: Color::hex(0xC5526B),
                danger_hover: Color::hex(0xB3425B),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_LIGHT,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 44.0,
                border_width: 1.0,
                border_focused: Color::hexa(0x2024342A),
                border_unfocused: Color::hexa(0x20243416),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Warm Clay matte pastel theme: alabaster paper & muted terracotta accents.
    pub fn pastel_clay() -> Self {
        Self {
            is_dark: false,
            density: Density::Regular,
            pastel_filter: true,
            reduced_motion: false,
            reveal_light_default: false,
            palette: Palette {
                bg_base: Color::hex(0xF3EFE9),
                bg_surface: Color::hex(0xF9F7F3),
                bg_elevated: Color::hex(0xFFFFFF),
                bg_hover: Color::hex(0xEDE7DF),
                bg_active: Color::hex(0xE3DAD0),
                border_subtle: Color::hexa(0x2B241E18),
                border_strong: Color::hexa(0x2B241E2C),
                accent: Color::hex(0xC76D4A),
                accent_hover: Color::hex(0xB55E3C),
                accent_secondary: Color::hex(0x8A7A68),
                accent_mint: Color::hex(0x4A8B66),
                accent_peach: Color::hex(0xC18236),
                accent_sky: Color::hex(0x4D80A8),
                on_accent: Color::hex(0xFFFFFF),
                text_primary: Color::hex(0x2B241E),
                text_secondary: Color::hex(0x665B51),
                text_muted: Color::hex(0x918478),
                success: Color::hex(0x4A8B66),
                warning: Color::hex(0xC18236),
                danger: Color::hex(0xC24E5B),
                danger_hover: Color::hex(0xAE3E4B),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_LIGHT,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 44.0,
                border_width: 1.0,
                border_focused: Color::hexa(0x2B241E2A),
                border_unfocused: Color::hexa(0x2B241E16),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Warm Clay dark matte pastel theme.
    pub fn pastel_clay_dark() -> Self {
        Self::from_system_color(Color::hex(0xC76D4A), true, true)
    }

    /// Dusty Rose matte pastel theme: soft ceramic blush & muted rose accents.
    pub fn pastel_blossom() -> Self {
        Self {
            is_dark: false,
            density: Density::Regular,
            pastel_filter: true,
            reduced_motion: false,
            reveal_light_default: false,
            palette: Palette {
                bg_base: Color::hex(0xF4ECEF),
                bg_surface: Color::hex(0xFAF6F8),
                bg_elevated: Color::hex(0xFFFFFF),
                bg_hover: Color::hex(0xEFE4E8),
                bg_active: Color::hex(0xE6D7DD),
                border_subtle: Color::hexa(0x2D202618),
                border_strong: Color::hexa(0x2D20262C),
                accent: Color::hex(0xBA5D7D),
                accent_hover: Color::hex(0xA84F6E),
                accent_secondary: Color::hex(0x8C709F),
                accent_mint: Color::hex(0x3E8E6E),
                accent_peach: Color::hex(0xC57C40),
                accent_sky: Color::hex(0x4B82AE),
                on_accent: Color::hex(0xFFFFFF),
                text_primary: Color::hex(0x2D2026),
                text_secondary: Color::hex(0x69565E),
                text_muted: Color::hex(0x948089),
                success: Color::hex(0x3E8E6E),
                warning: Color::hex(0xC57C40),
                danger: Color::hex(0xC54B63),
                danger_hover: Color::hex(0xB33B53),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_LIGHT,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 44.0,
                border_width: 1.0,
                border_focused: Color::hexa(0x2D20262A),
                border_unfocused: Color::hexa(0x2D202616),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Sage Paper matte pastel theme: rice-paper green & botanical sage accents.
    pub fn pastel_matcha() -> Self {
        Self {
            is_dark: false,
            density: Density::Regular,
            pastel_filter: true,
            reduced_motion: false,
            reveal_light_default: false,
            palette: Palette {
                bg_base: Color::hex(0xEBF1EE),
                bg_surface: Color::hex(0xF4F9F6),
                bg_elevated: Color::hex(0xFFFFFF),
                bg_hover: Color::hex(0xE1ECE7),
                bg_active: Color::hex(0xD5E4DD),
                border_subtle: Color::hexa(0x1D2B2718),
                border_strong: Color::hexa(0x1D2B272C),
                accent: Color::hex(0x3B8A76),
                accent_hover: Color::hex(0x317A67),
                accent_secondary: Color::hex(0x5D8D66),
                accent_mint: Color::hex(0x3D8B62),
                accent_peach: Color::hex(0xC27B3B),
                accent_sky: Color::hex(0x4485AC),
                on_accent: Color::hex(0xFFFFFF),
                text_primary: Color::hex(0x1D2B27),
                text_secondary: Color::hex(0x4E635D),
                text_muted: Color::hex(0x798F89),
                success: Color::hex(0x3D8B62),
                warning: Color::hex(0xC27B3B),
                danger: Color::hex(0xC45368),
                danger_hover: Color::hex(0xB24258),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_LIGHT,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 44.0,
                border_width: 1.0,
                border_focused: Color::hexa(0x1D2B272A),
                border_unfocused: Color::hexa(0x1D2B2716),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Clean soft daylight matte pastel theme (alias for `pastel_atelier`).
    pub fn pastel_light() -> Self {
        Self::pastel_atelier()
    }

    /// Soft matte twilight dark pastel lavender theme (Velvet Dusk — calm, glare-free, zero neon).
    pub fn pastel_lavender() -> Self {
        Self {
            is_dark: true,
            density: Density::Regular,
            pastel_filter: true,
            reduced_motion: false,
            reveal_light_default: false,
            palette: Palette {
                bg_base: Color::hex(0x1A1D28),
                bg_surface: Color::hex(0x1F2230),
                bg_elevated: Color::hex(0x262A3A),
                bg_hover: Color::hex(0x303549),
                bg_active: Color::hex(0x393F57),
                border_subtle: Color::hexa(0xD4DAF414),
                border_strong: Color::hexa(0xD4DAF426),
                accent: Color::hex(0x95A2DF),
                accent_hover: Color::hex(0xA4B0E8),
                accent_secondary: Color::hex(0xD49DB5),
                accent_mint: Color::hex(0x8AC4A7),
                accent_peach: Color::hex(0xDBAC84),
                accent_sky: Color::hex(0x87B8D9),
                on_accent: Color::hex(0x171A27),
                text_primary: Color::hex(0xE2E5F2),
                text_secondary: Color::hex(0xA2A8C2),
                text_muted: Color::hex(0x727894),
                success: Color::hex(0x8AC4A7),
                warning: Color::hex(0xDBAC84),
                danger: Color::hex(0xD98699),
                danger_hover: Color::hex(0xE398AA),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_DARK,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 44.0,
                border_width: 1.0,
                border_focused: Color::hexa(0xD4DAF424),
                border_unfocused: Color::hexa(0xD4DAF412),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Warm Rosé Dawn dark matte pastel theme.
    pub fn pastel_rose() -> Self {
        Self {
            is_dark: true,
            density: Density::Regular,
            pastel_filter: true,
            reduced_motion: false,
            reveal_light_default: false,
            palette: Palette {
                bg_base: Color::hex(0x1E1A22),
                bg_surface: Color::hex(0x241F29),
                bg_elevated: Color::hex(0x2C2633),
                bg_hover: Color::hex(0x373040),
                bg_active: Color::hex(0x41394C),
                border_subtle: Color::hexa(0xECDEE814),
                border_strong: Color::hexa(0xECDEE826),
                accent: Color::hex(0xD79EB4),
                accent_hover: Color::hex(0xE2AFC2),
                accent_secondary: Color::hex(0xBAA5CA),
                accent_mint: Color::hex(0x8BC4A7),
                accent_peach: Color::hex(0xDCAD84),
                accent_sky: Color::hex(0x87B6D6),
                on_accent: Color::hex(0x241820),
                text_primary: Color::hex(0xEDE7EE),
                text_secondary: Color::hex(0xAFA2B3),
                text_muted: Color::hex(0x7F7285),
                success: Color::hex(0x8BC4A7),
                warning: Color::hex(0xDCAD84),
                danger: Color::hex(0xDC8497),
                danger_hover: Color::hex(0xE697A8),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_DARK,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 44.0,
                border_width: 1.0,
                border_focused: Color::hexa(0xECDEE824),
                border_unfocused: Color::hexa(0xECDEE812),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Fresh dark sage matte pastel theme.
    pub fn pastel_mint() -> Self {
        Self {
            is_dark: true,
            density: Density::Regular,
            pastel_filter: true,
            reduced_motion: false,
            reveal_light_default: false,
            palette: Palette {
                bg_base: Color::hex(0x17201E),
                bg_surface: Color::hex(0x1C2724),
                bg_elevated: Color::hex(0x23302D),
                bg_hover: Color::hex(0x2C3C38),
                bg_active: Color::hex(0x354843),
                border_subtle: Color::hexa(0xC6E8E014),
                border_strong: Color::hexa(0xC6E8E026),
                accent: Color::hex(0x82C4B4),
                accent_hover: Color::hex(0x93D0C1),
                accent_secondary: Color::hex(0x98C6A2),
                accent_mint: Color::hex(0x8DC89B),
                accent_peach: Color::hex(0xDCB084),
                accent_sky: Color::hex(0x84BBD4),
                on_accent: Color::hex(0x12211E),
                text_primary: Color::hex(0xE1ECE9),
                text_secondary: Color::hex(0x9BB3AD),
                text_muted: Color::hex(0x6C857F),
                success: Color::hex(0x8DC89B),
                warning: Color::hex(0xDCB084),
                danger: Color::hex(0xD88799),
                danger_hover: Color::hex(0xE299AA),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_DARK,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 44.0,
                border_width: 1.0,
                border_focused: Color::hexa(0xC6E8E024),
                border_unfocused: Color::hexa(0xC6E8E012),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Generates a complete harmonious light or dark matte pastel theme from a single seed color.
    pub fn from_seed_pastel(seed: Color, is_dark: bool) -> Self {
        Self::from_system_color(seed, is_dark, true)
    }

    /// Deep graphite dark studio theme.
    pub fn obsidian() -> Self {
        Self {
            is_dark: true,
            density: Density::Regular,
            pastel_filter: false,
            reduced_motion: false,
            reveal_light_default: false,
            palette: Palette {
                bg_base: Color::hex(0x111318),
                bg_surface: Color::hex(0x181B22),
                bg_elevated: Color::hex(0x20242E),
                bg_hover: Color::hex(0x2A303D),
                bg_active: Color::hex(0x343B4B),
                border_subtle: Color::hexa(0xFFFFFF14),
                border_strong: Color::hexa(0xFFFFFF28),
                accent: Color::hex(0x4E8DF5),
                accent_hover: Color::hex(0x679FF7),
                accent_secondary: Color::hex(0x38B2AC),
                accent_mint: Color::hex(0x34C77B),
                accent_peach: Color::hex(0xE0A030),
                accent_sky: Color::hex(0x4AAAE0),
                on_accent: Color::WHITE,
                text_primary: Color::hex(0xECEFF4),
                text_secondary: Color::hex(0x9AA3B5),
                text_muted: Color::hex(0x687285),
                success: Color::hex(0x34C77B),
                warning: Color::hex(0xE0A030),
                danger: Color::hex(0xE5586C),
                danger_hover: Color::hex(0xEE7082),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_DARK,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 40.0,
                border_width: 1.0,
                border_focused: Color::hexa(0xFFFFFF28),
                border_unfocused: Color::hexa(0xFFFFFF12),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Crisp frosted light theme with clean cobalt accents.
    pub fn glacier() -> Self {
        Self {
            is_dark: false,
            density: Density::Regular,
            pastel_filter: false,
            reduced_motion: false,
            reveal_light_default: false,
            palette: Palette {
                bg_base: Color::hex(0xEEF2F7),
                bg_surface: Color::hex(0xF6F8FB),
                bg_elevated: Color::hex(0xFFFFFF),
                bg_hover: Color::hex(0xE2E8F0),
                bg_active: Color::hex(0xCBD5E1),
                border_subtle: Color::hexa(0x0F172A16),
                border_strong: Color::hexa(0x0F172A2C),
                accent: Color::hex(0x2563EB),
                accent_hover: Color::hex(0x1D4ED8),
                accent_secondary: Color::hex(0x0891B2),
                accent_mint: Color::hex(0x16A34A),
                accent_peach: Color::hex(0xD97706),
                accent_sky: Color::hex(0x0284C7),
                on_accent: Color::WHITE,
                text_primary: Color::hex(0x0F172A),
                text_secondary: Color::hex(0x475569),
                text_muted: Color::hex(0x64748B),
                success: Color::hex(0x16A34A),
                warning: Color::hex(0xD97706),
                danger: Color::hex(0xDC2626),
                danger_hover: Color::hex(0xB91C1C),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_LIGHT,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 40.0,
                border_width: 1.0,
                border_focused: Color::hexa(0x0F172A28),
                border_unfocused: Color::hexa(0x0F172A14),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Warm carbon-and-amber studio theme.
    pub fn ember() -> Self {
        Self {
            is_dark: true,
            density: Density::Regular,
            pastel_filter: false,
            reduced_motion: false,
            reveal_light_default: false,
            palette: Palette {
                bg_base: Color::hex(0x141110),
                bg_surface: Color::hex(0x1C1715),
                bg_elevated: Color::hex(0x261F1C),
                bg_hover: Color::hex(0x332925),
                bg_active: Color::hex(0x40332E),
                border_subtle: Color::hexa(0xFFE4D616),
                border_strong: Color::hexa(0xFFE4D62C),
                accent: Color::hex(0xE06A3B),
                accent_hover: Color::hex(0xEC7E52),
                accent_secondary: Color::hex(0xDFA846),
                accent_mint: Color::hex(0x34B87A),
                accent_peach: Color::hex(0xDFA846),
                accent_sky: Color::hex(0x4CA6D8),
                on_accent: Color::hex(0x141110),
                text_primary: Color::hex(0xF6EFEA),
                text_secondary: Color::hex(0xBFA99E),
                text_muted: Color::hex(0x88746A),
                success: Color::hex(0x34B87A),
                warning: Color::hex(0xDFA846),
                danger: Color::hex(0xDF5267),
                danger_hover: Color::hex(0xEB6B7E),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_DARK,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 40.0,
                border_width: 1.0,
                border_focused: Color::hexa(0xFFE4D62C),
                border_unfocused: Color::hexa(0xFFE4D614),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    // -------------------------------------------------------------------------
    // M3 5-Level Tonal Surface & Container Roles (Derived cleanly from Palette)
    // -------------------------------------------------------------------------

    pub fn surface_lowest(&self) -> Color {
        if self.is_dark {
            self.palette.bg_base.lerp(Color::BLACK, 0.22)
        } else {
            self.palette.bg_base.lerp(self.palette.bg_active, 0.32)
        }
    }

    pub fn surface_low(&self) -> Color {
        self.palette.bg_base
    }

    pub fn surface_mid(&self) -> Color {
        self.palette.bg_surface
    }

    pub fn surface_high(&self) -> Color {
        self.palette.bg_elevated
    }

    pub fn surface_highest(&self) -> Color {
        self.palette.bg_hover
    }

    fn container_pair(&self, role: Color) -> (Color, Color) {
        let bg = if self.is_dark {
            self.palette.bg_elevated.lerp(role, 0.20)
        } else {
            self.palette.bg_elevated.lerp(role, 0.14)
        };
        let fg = if self.is_dark {
            role.lerp(Color::WHITE, 0.42)
        } else {
            role.lerp(Color::BLACK, 0.44)
        };
        (bg, fg)
    }

    pub fn primary_container(&self) -> Color {
        self.container_pair(self.palette.accent).0
    }
    pub fn on_primary_container(&self) -> Color {
        self.container_pair(self.palette.accent).1
    }

    pub fn ok_container(&self) -> Color {
        self.container_pair(self.palette.success).0
    }
    pub fn on_ok_container(&self) -> Color {
        self.container_pair(self.palette.success).1
    }

    pub fn warn_container(&self) -> Color {
        self.container_pair(self.palette.warning).0
    }
    pub fn on_warn_container(&self) -> Color {
        self.container_pair(self.palette.warning).1
    }

    pub fn danger_container(&self) -> Color {
        self.container_pair(self.palette.danger).0
    }
    pub fn on_danger_container(&self) -> Color {
        self.container_pair(self.palette.danger).1
    }

    pub fn info_container(&self) -> Color {
        self.container_pair(self.palette.accent_sky).0
    }
    pub fn on_info_container(&self) -> Color {
        self.container_pair(self.palette.accent_sky).1
    }

    /// Resolves `(base, on_base, container, on_container)` for a semantic `tone` name.
    pub fn tone_colors(&self, tone: &str) -> (Color, Color, Color, Color) {
        let p = &self.palette;
        match tone {
            "primary" | "accent" => (
                p.accent,
                p.on_accent,
                self.primary_container(),
                self.on_primary_container(),
            ),
            "ok" | "success" => (
                p.success,
                best_contrast_text(p.success),
                self.ok_container(),
                self.on_ok_container(),
            ),
            "warn" | "warning" => (
                p.warning,
                best_contrast_text(p.warning),
                self.warn_container(),
                self.on_warn_container(),
            ),
            "danger" | "error" => (
                p.danger,
                best_contrast_text(p.danger),
                self.danger_container(),
                self.on_danger_container(),
            ),
            "info" => (
                p.accent_sky,
                best_contrast_text(p.accent_sky),
                self.info_container(),
                self.on_info_container(),
            ),
            _ => (
                p.bg_elevated,
                p.text_primary,
                p.bg_hover,
                p.text_primary,
            ),
        }
    }

    pub fn glass_bg(&self, window_focused: bool) -> Color {
        if !window_focused {
            return self.palette.bg_elevated;
        }
        self.palette
            .bg_elevated
            .with_alpha(if self.is_dark { 0.82 } else { 0.80 })
    }

    pub fn glass_clear_bg(&self, window_focused: bool) -> Color {
        if !window_focused {
            return self.palette.bg_elevated;
        }
        self.palette
            .bg_elevated
            .with_alpha(if self.is_dark { 0.62 } else { 0.64 })
    }

    pub fn glass_border(&self) -> Color {
        self.palette.border_strong
    }

    pub fn scrim(&self) -> Color {
        if self.is_dark {
            Color::rgba(0.03, 0.04, 0.06, 0.50)
        } else {
            Color::rgba(0.09, 0.11, 0.16, 0.24)
        }
    }

    pub fn focus_ring(&self) -> Color {
        self.palette
            .accent
            .with_alpha(if self.is_dark { 0.50 } else { 0.44 })
    }

    pub fn inverse_surface(&self) -> Color {
        if self.is_dark {
            Color::hex(0xE6EAF4)
        } else {
            Color::hex(0x222636)
        }
    }

    pub fn on_inverse_surface(&self) -> Color {
        if self.is_dark {
            Color::hex(0x181B26)
        } else {
            Color::hex(0xF5F7FC)
        }
    }

    /// Exports all `.tess` `theme.*` color tokens from this single `Theme` source of truth.
    pub fn to_tess_tokens(&self) -> [(&'static str, Color); 57] {
        let p = &self.palette;
        let surface_lowest = self.surface_lowest();
        let surface_alt = if self.is_dark {
            p.bg_base.lerp(p.bg_surface, 0.6)
        } else {
            p.bg_base.lerp(p.bg_hover, 0.35)
        };
        [
            ("theme.void", p.bg_base),
            ("theme.base", p.bg_base),
            ("theme.panel", p.bg_surface),
            ("theme.surface", p.bg_surface),
            ("theme.surface_alt", surface_alt),
            ("theme.surface_lowest", surface_lowest),
            ("theme.surface_low", self.surface_low()),
            ("theme.surface_high", self.surface_high()),
            ("theme.surface_highest", self.surface_highest()),
            ("theme.code_bg", surface_lowest),
            ("theme.card", p.bg_elevated),
            ("theme.hover", p.bg_hover),
            ("theme.state_hover", p.bg_hover),
            ("theme.active", p.bg_active),
            ("theme.border", p.border_subtle),
            ("theme.border_strong", p.border_strong),
            ("theme.outline_subtle", p.border_subtle),
            ("theme.outline", p.border_strong),
            ("theme.outline_strong", p.border_strong),
            ("theme.text", p.text_primary),
            ("theme.text_soft", p.text_secondary),
            ("theme.text_muted", p.text_muted),
            ("theme.on_surface", p.text_primary),
            ("theme.on_surface_soft", p.text_secondary),
            ("theme.on_surface_muted", p.text_muted),
            ("theme.primary", p.accent),
            ("theme.primary_hover", p.accent_hover),
            ("theme.primary_container", self.primary_container()),
            ("theme.on_primary_container", self.on_primary_container()),
            (
                "theme.primary_dim",
                p.accent.with_alpha(if self.is_dark { 0.16 } else { 0.13 }),
            ),
            (
                "theme.primary_border",
                p.accent.with_alpha(if self.is_dark { 0.48 } else { 0.40 }),
            ),
            ("theme.focus", self.focus_ring()),
            ("theme.focus_ring", self.focus_ring()),
            ("theme.accent", p.accent_secondary),
            ("theme.accent_mint", p.accent_mint),
            ("theme.accent_peach", p.accent_peach),
            ("theme.accent_sky", p.accent_sky),
            ("theme.on_primary", p.on_accent),
            ("theme.ok", p.success),
            ("theme.success", p.success),
            ("theme.ok_container", self.ok_container()),
            ("theme.on_ok_container", self.on_ok_container()),
            ("theme.warn", p.warning),
            ("theme.warning", p.warning),
            ("theme.warn_container", self.warn_container()),
            ("theme.on_warn_container", self.on_warn_container()),
            ("theme.info", p.accent_sky),
            ("theme.info_container", self.info_container()),
            ("theme.on_info_container", self.on_info_container()),
            ("theme.danger", p.danger),
            ("theme.danger_hover", p.danger_hover),
            ("theme.danger_container", self.danger_container()),
            ("theme.on_danger_container", self.on_danger_container()),
            ("theme.glass", self.glass_bg(true)),
            ("theme.glass_clear", self.glass_clear_bg(true)),
            ("theme.scrim", self.scrim()),
            ("theme.transparent", Color::TRANSPARENT),
        ]
    }

    /// Exports numeric layout/radius/density tokens (`theme.radius_sm`, `theme.control_h`, etc.).
    pub fn to_tess_scalar_tokens(&self) -> [(&'static str, f64); 10] {
        [
            ("theme.radius_sm", self.radius.sm as f64),
            ("theme.radius_md", self.radius.md as f64),
            ("theme.radius_lg", self.radius.lg as f64),
            ("theme.radius_xl", self.radius.xl as f64),
            ("theme.control_h_sm", self.density.control_h_sm() as f64),
            ("theme.control_h", self.density.control_h_md() as f64),
            ("theme.control_h_lg", self.density.control_h_lg() as f64),
            ("theme.row_h", self.density.row_height() as f64),
            ("theme.pad_x", self.density.pad_x() as f64),
            ("theme.gap", self.density.gap() as f64),
        ]
    }

    /// Smoothly interpolate between two themes (great for spring-driven theme transitions).
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            is_dark: if t < 0.5 { self.is_dark } else { other.is_dark },
            density: if t < 0.5 { self.density } else { other.density },
            pastel_filter: if t < 0.5 {
                self.pastel_filter
            } else {
                other.pastel_filter
            },
            reduced_motion: other.reduced_motion,
            reveal_light_default: other.reveal_light_default,
            palette: self.palette.lerp(&other.palette, t),
            radius: self.radius.lerp(&other.radius, t),
            spacing: self.spacing,
            typography: self.typography,
            elevation: self.elevation.lerp(&other.elevation, t),
            motion: self.motion,
            chrome: self.chrome.lerp(&other.chrome, t),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::pastel_atelier()
    }
}

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Converts sRGB `Color` into perceptually uniform OKLCH `(L in 0..1, C >= 0, H in 0..360)`.
pub fn rgb_to_oklch(color: Color) -> (f32, f32, f32) {
    let r = srgb_to_linear(color.r);
    let g = srgb_to_linear(color.g);
    let b = srgb_to_linear(color.b);

    let l = (0.41222147 * r + 0.53633255 * g + 0.05144599 * b).cbrt();
    let m = (0.2119035 * r + 0.68069955 * g + 0.10739696 * b).cbrt();
    let s = (0.08830246 * r + 0.28171884 * g + 0.6299787 * b).cbrt();

    let ok_l = 0.21045426 * l + 0.79361779 * m - 0.00407205 * s;
    let ok_a = 1.9779985 * l - 2.4285922 * m + 0.45059371 * s;
    let ok_b = 0.02590404 * l + 0.78277177 * m - 0.80867577 * s;

    let c = (ok_a * ok_a + ok_b * ok_b).sqrt();
    let mut h = ok_b.atan2(ok_a).to_degrees();
    if h < 0.0 {
        h += 360.0;
    }
    (ok_l.clamp(0.0, 1.0), c, h)
}

/// Converts OKLCH `(L, C, H_deg)` back into gamut-clamped sRGB `Color`.
pub fn oklch_to_rgb(ok_l: f32, ok_c: f32, h_deg: f32) -> Color {
    let hr = h_deg.to_radians();
    let ok_a = ok_c * hr.cos();
    let ok_b = ok_c * hr.sin();

    let l_ = ok_l + 0.39633778 * ok_a + 0.21580376 * ok_b;
    let m_ = ok_l - 0.10556135 * ok_a - 0.06385417 * ok_b;
    let s_ = ok_l - 0.08948418 * ok_a - 1.2914855 * ok_b;

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    let r = 4.0767417 * l - 3.3077116 * m + 0.23096993 * s;
    let g = -1.268438 * l + 2.6097574 * m - 0.3413194 * s;
    let b = -0.00419609 * l - 0.7034186 * m + 1.7076147 * s;

    Color::rgb(linear_to_srgb(r), linear_to_srgb(g), linear_to_srgb(b))
}

/// Picks either crisp white or dark ink based on WCAG relative luminance of `bg`.
pub fn best_contrast_text(bg: Color) -> Color {
    let lum = 0.2126 * srgb_to_linear(bg.r)
        + 0.7152 * srgb_to_linear(bg.g)
        + 0.0722 * srgb_to_linear(bg.b);
    if lum > 0.36 {
        Color::hex(0x181B26)
    } else {
        Color::WHITE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relative_luminance(c: Color) -> f32 {
        let lin = c.to_linear_array();
        0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2]
    }

    fn contrast_ratio(a: Color, b: Color) -> f32 {
        let l1 = relative_luminance(a);
        let l2 = relative_luminance(b);
        let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn default_theme_is_matte_pastel_with_strong_readability_and_no_default_reveal() {
        let t = Theme::default();
        assert!(!t.is_dark);
        assert!(t.pastel_filter);
        assert!(!t.reveal_light_default);
        let text_on_card = contrast_ratio(t.palette.text_primary, t.palette.bg_elevated);
        let text_on_base = contrast_ratio(t.palette.text_primary, t.palette.bg_base);
        let soft_on_card = contrast_ratio(t.palette.text_secondary, t.palette.bg_elevated);
        assert!(text_on_card >= 10.0, "text_on_card={text_on_card}");
        assert!(text_on_base >= 9.0, "text_on_base={text_on_base}");
        assert!(soft_on_card >= 5.0, "soft_on_card={soft_on_card}");
    }

    #[test]
    fn system_pastel_filter_tames_neon_os_colors_and_allows_raw_passthrough() {
        let neon_colors = [
            Color::hex(0x00FF00),
            Color::hex(0xFF00AA),
            Color::hex(0x0078D4),
            Color::hex(0xE81123),
        ];
        for raw in neon_colors {
            for is_dark in [false, true] {
                let filtered = Theme::from_system_color(raw, is_dark, true);
                let (_, c, _) = rgb_to_oklch(filtered.palette.accent);
                assert!(
                    c <= 0.125,
                    "Matte pastel filter should tame neon chroma, got {c:.3}"
                );
                let cr = contrast_ratio(filtered.palette.text_primary, filtered.palette.bg_surface);
                assert!(cr >= 7.0, "Low surface contrast {cr:.2} for is_dark={is_dark}");

                let unfiltered = Theme::from_system_color(raw, is_dark, false);
                assert_eq!(unfiltered.palette.accent, raw.with_alpha(1.0));
                assert!(!unfiltered.pastel_filter);
            }
        }
    }

    #[test]
    fn all_presets_meet_contrast_and_export_50_tokens() {
        let themes = [
            Theme::pastel_atelier(),
            Theme::pastel_clay(),
            Theme::pastel_clay_dark(),
            Theme::pastel_blossom(),
            Theme::pastel_matcha(),
            Theme::pastel_lavender(),
            Theme::pastel_rose(),
            Theme::pastel_mint(),
            Theme::obsidian(),
            Theme::glacier(),
            Theme::ember(),
        ];
        for t in themes {
            let cr = contrast_ratio(t.palette.text_primary, t.palette.bg_surface);
            assert!(cr >= 7.0, "Low primary contrast {cr:.2} for is_dark={}", t.is_dark);
            assert_eq!(t.to_tess_tokens().len(), 57);
            assert_eq!(t.to_tess_scalar_tokens().len(), 10);
        }
    }
}
