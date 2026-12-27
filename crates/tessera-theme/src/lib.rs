//! Single-source design token & runtime-switchable theme system for Tessera.
//!
//! Shared directly between `tessera-ui` (`.tess` bindings) and low-level `TesseraApp` code.
//! Centered around Tessera's signature bright-pastel desktop design language: airy porcelain
//! surfaces, crisp ink typography, fine hairline contours, and soft harmonious pastel accents.

use tessera_anim::SpringConfig;
use tessera_core::Color;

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

/// Standardized surface specular highlight & shadow elevation tokens.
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
    /// Hover color, focus ring, micro button press (`k=380, d=28`).
    pub micro: SpringConfig,
    /// Toggles, checkboxes, radios, sliders, segmented indicators (`k=340, d=25`).
    pub control: SpringConfig,
    /// Cards, modals, accordions, enter/exit transitions (`k=280, d=24`).
    pub surface: SpringConfig,
    /// Playful overshoot feedback (`k=320, d=16`).
    pub bouncy: SpringConfig,
    /// Smooth scroll & theme cross-fades (`k=220, d=25`).
    pub gentle: SpringConfig,
    /// Standard hover lift in logical pixels (`-1.5px`).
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

/// Complete design token bundle. Bright Pastel Atelier is the canonical default theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub is_dark: bool,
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
    md: 9.0,
    lg: 13.0,
    xl: 16.0,
};

const DEFAULT_SPACING: SpacingTokens = SpacingTokens {
    xs: 4.0,
    sm: 8.0,
    md: 14.0,
    lg: 20.0,
    xl: 28.0,
};

const DEFAULT_TYPOGRAPHY: TypographyTokens = TypographyTokens {
    display: 20.0,
    heading: 15.5,
    title: 14.0,
    body: 13.0,
    caption: 12.0,
    micro: 11.0,
};

const DEFAULT_ELEVATION_DARK: ElevationTokens = ElevationTokens {
    card_highlight: 0.08,
    button_highlight: 0.07,
    primary_highlight: 0.20,
    modal_highlight: 0.12,
    shadow_sm: 10.0,
    shadow_md: 24.0,
    shadow_lg: 44.0,
};

const DEFAULT_ELEVATION_LIGHT: ElevationTokens = ElevationTokens {
    card_highlight: 0.0,
    button_highlight: 0.0,
    primary_highlight: 0.14,
    modal_highlight: 0.0,
    shadow_sm: 8.0,
    shadow_md: 16.0,
    shadow_lg: 32.0,
};

const DEFAULT_MOTION: MotionTokens = MotionTokens {
    micro: SpringConfig::new(380.0, 28.0, 1.0),
    control: SpringConfig::new(340.0, 25.0, 1.0),
    surface: SpringConfig::new(280.0, 24.0, 1.0),
    bouncy: SpringConfig::new(320.0, 16.0, 1.0),
    gentle: SpringConfig::new(220.0, 25.0, 1.0),
    hover_lift: -1.5,
    press_scale: 0.96,
};

impl Theme {
    /// Signature bright pastel Atelier theme: airy lavender-porcelain canvas,
    /// pure crisp cards, fine slate contours, and luminous pastel periwinkle accents.
    pub fn pastel_atelier() -> Self {
        Self {
            is_dark: false,
            palette: Palette {
                bg_base: Color::hex(0xEFEFF8),
                bg_surface: Color::hex(0xFFFFFF),
                bg_elevated: Color::hex(0xFFFFFF),
                bg_hover: Color::hex(0xE8EAF8),
                bg_active: Color::hex(0xDCE0F5),
                border_subtle: Color::hexa(0x2B325222),
                border_strong: Color::hexa(0x2B325240),
                accent: Color::hex(0x6D7AF2),
                accent_hover: Color::hex(0x5B69E6),
                accent_secondary: Color::hex(0xDF6EA9),
                accent_mint: Color::hex(0x2FA378),
                accent_peach: Color::hex(0xE88246),
                accent_sky: Color::hex(0x2C9AD4),
                on_accent: Color::hex(0xFFFFFF),
                text_primary: Color::hex(0x1F2438),
                text_secondary: Color::hex(0x525A78),
                text_muted: Color::hex(0x7F87A6),
                success: Color::hex(0x2FA378),
                warning: Color::hex(0xE07D3E),
                danger: Color::hex(0xDC5574),
                danger_hover: Color::hex(0xCA4363),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_LIGHT,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 48.0,
                border_width: 1.0,
                border_focused: Color::hexa(0x6D7AF288),
                border_unfocused: Color::hexa(0x2E345420),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Bright warm Blossom Cream pastel theme: soft blush-porcelain & rose-coral accents.
    pub fn pastel_blossom() -> Self {
        Self {
            is_dark: false,
            palette: Palette {
                bg_base: Color::hex(0xF7EEED),
                bg_surface: Color::hex(0xFFFFFF),
                bg_elevated: Color::hex(0xFFFFFF),
                bg_hover: Color::hex(0xF3E2DF),
                bg_active: Color::hex(0xEBD4D0),
                border_subtle: Color::hexa(0x4E323B22),
                border_strong: Color::hexa(0x4E323B3E),
                accent: Color::hex(0xDC668A),
                accent_hover: Color::hex(0xCC5378),
                accent_secondary: Color::hex(0x8D74EC),
                accent_mint: Color::hex(0x329E7A),
                accent_peach: Color::hex(0xE5844A),
                accent_sky: Color::hex(0x3596CF),
                on_accent: Color::hex(0xFFFFFF),
                text_primary: Color::hex(0x2B1E25),
                text_secondary: Color::hex(0x69545E),
                text_muted: Color::hex(0x96808A),
                success: Color::hex(0x329E7A),
                warning: Color::hex(0xDE7D41),
                danger: Color::hex(0xD94B67),
                danger_hover: Color::hex(0xC63B57),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_LIGHT,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 48.0,
                border_width: 1.0,
                border_focused: Color::hexa(0xDC668A88),
                border_unfocused: Color::hexa(0x4E323B20),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Bright serene Matcha Mist pastel theme: fresh sage-paper & botanical teal-mint accents.
    pub fn pastel_matcha() -> Self {
        Self {
            is_dark: false,
            palette: Palette {
                bg_base: Color::hex(0xEBF3F0),
                bg_surface: Color::hex(0xFFFFFF),
                bg_elevated: Color::hex(0xFFFFFF),
                bg_hover: Color::hex(0xDEECE7),
                bg_active: Color::hex(0xCFE2DB),
                border_subtle: Color::hexa(0x22423A22),
                border_strong: Color::hexa(0x22423A3E),
                accent: Color::hex(0x2A9A87),
                accent_hover: Color::hex(0x218776),
                accent_secondary: Color::hex(0x4EA162),
                accent_mint: Color::hex(0x389D6D),
                accent_peach: Color::hex(0xE38A47),
                accent_sky: Color::hex(0x2F95C8),
                on_accent: Color::hex(0xFFFFFF),
                text_primary: Color::hex(0x1B2B28),
                text_secondary: Color::hex(0x4C645E),
                text_muted: Color::hex(0x7B948D),
                success: Color::hex(0x389D6D),
                warning: Color::hex(0xDC813D),
                danger: Color::hex(0xDA536E),
                danger_hover: Color::hex(0xC8415C),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_LIGHT,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 48.0,
                border_width: 1.0,
                border_focused: Color::hexa(0x2A9A8788),
                border_unfocused: Color::hexa(0x22423A20),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Clean soft daylight pastel theme (sky-lavender bright variant).
    pub fn pastel_light() -> Self {
        Self::pastel_atelier()
    }

    /// Soft twilight dark pastel lavender theme (for low-light sessions without harsh neon glare).
    pub fn pastel_lavender() -> Self {
        Self {
            is_dark: true,
            palette: Palette {
                bg_base: Color::hex(0x141621),
                bg_surface: Color::hex(0x1B1E2C),
                bg_elevated: Color::hex(0x25283B),
                bg_hover: Color::hex(0x2E3249),
                bg_active: Color::hex(0x383D58),
                border_subtle: Color::hexa(0xCAD3F514),
                border_strong: Color::hexa(0xCAD3F52A),
                accent: Color::hex(0xB4BEFE),
                accent_hover: Color::hex(0xC6CEFF),
                accent_secondary: Color::hex(0xF5C2E7),
                accent_mint: Color::hex(0xA6E3A1),
                accent_peach: Color::hex(0xFAB387),
                accent_sky: Color::hex(0x89DCEB),
                on_accent: Color::hex(0x161824),
                text_primary: Color::hex(0xE8ECFC),
                text_secondary: Color::hex(0xA6ADC8),
                text_muted: Color::hex(0x707798),
                success: Color::hex(0xA6E3A1),
                warning: Color::hex(0xFAB387),
                danger: Color::hex(0xF38BA8),
                danger_hover: Color::hex(0xF7A3BA),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_DARK,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 48.0,
                border_width: 1.0,
                border_focused: Color::hexa(0xB4BEFE88),
                border_unfocused: Color::hexa(0xCAD3F51A),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Warm Rosé Dawn dark pastel theme.
    pub fn pastel_rose() -> Self {
        Self {
            is_dark: true,
            palette: Palette {
                bg_base: Color::hex(0x16141F),
                bg_surface: Color::hex(0x1E1B2B),
                bg_elevated: Color::hex(0x28243A),
                bg_hover: Color::hex(0x332E4A),
                bg_active: Color::hex(0x3F395B),
                border_subtle: Color::hexa(0xE0DEF414),
                border_strong: Color::hexa(0xE0DEF42A),
                accent: Color::hex(0xEBBCBA),
                accent_hover: Color::hex(0xF3CDCB),
                accent_secondary: Color::hex(0xC4A7E7),
                accent_mint: Color::hex(0x9CCFD8),
                accent_peach: Color::hex(0xF6C177),
                accent_sky: Color::hex(0x9CCFD8),
                on_accent: Color::hex(0x1E1722),
                text_primary: Color::hex(0xECEAF8),
                text_secondary: Color::hex(0xA8A3BE),
                text_muted: Color::hex(0x767090),
                success: Color::hex(0x9CCFD8),
                warning: Color::hex(0xF6C177),
                danger: Color::hex(0xEB6F92),
                danger_hover: Color::hex(0xF089A6),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_DARK,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 48.0,
                border_width: 1.0,
                border_focused: Color::hexa(0xEBBCBA88),
                border_unfocused: Color::hexa(0xE0DEF41A),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Fresh dark sage & pastel mint theme.
    pub fn pastel_mint() -> Self {
        Self {
            is_dark: true,
            palette: Palette {
                bg_base: Color::hex(0x101817),
                bg_surface: Color::hex(0x172220),
                bg_elevated: Color::hex(0x202F2C),
                bg_hover: Color::hex(0x2A3C38),
                bg_active: Color::hex(0x344A45),
                border_subtle: Color::hexa(0xB8EDE314),
                border_strong: Color::hexa(0xB8EDE32A),
                accent: Color::hex(0x94E2D5),
                accent_hover: Color::hex(0xACECE1),
                accent_secondary: Color::hex(0xA6E3A1),
                accent_mint: Color::hex(0xA6E3A1),
                accent_peach: Color::hex(0xF9E2AF),
                accent_sky: Color::hex(0x89DCEB),
                on_accent: Color::hex(0x0E1A18),
                text_primary: Color::hex(0xE6F4F1),
                text_secondary: Color::hex(0x9CB8B2),
                text_muted: Color::hex(0x698780),
                success: Color::hex(0xA6E3A1),
                warning: Color::hex(0xF9E2AF),
                danger: Color::hex(0xF38BA8),
                danger_hover: Color::hex(0xF7A3BA),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_DARK,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 48.0,
                border_width: 1.0,
                border_focused: Color::hexa(0x94E2D588),
                border_unfocused: Color::hexa(0xB8EDE31C),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Generates a complete harmonious bright or dark pastel theme from a single seed color.
    pub fn from_seed_pastel(seed: Color, is_dark: bool) -> Self {
        let (h, _, _) = rgb_to_hsl(seed.r, seed.g, seed.b);
        let accent = if is_dark {
            hsl_to_color(h, 0.72, 0.78)
        } else {
            hsl_to_color(h, 0.66, 0.54)
        };
        let accent_hover = if is_dark {
            hsl_to_color(h, 0.78, 0.85)
        } else {
            hsl_to_color(h, 0.70, 0.48)
        };
        let accent_secondary =
            hsl_to_color((h + 46.0) % 360.0, 0.62, if is_dark { 0.80 } else { 0.58 });
        let accent_mint = hsl_to_color(154.0, 0.54, if is_dark { 0.76 } else { 0.41 });
        let accent_peach = hsl_to_color(24.0, 0.78, if is_dark { 0.75 } else { 0.56 });
        let accent_sky = hsl_to_color(200.0, 0.68, if is_dark { 0.74 } else { 0.48 });
        let danger = hsl_to_color(346.0, 0.68, if is_dark { 0.74 } else { 0.56 });

        let palette = if is_dark {
            Palette {
                bg_base: hsl_to_color(h, 0.16, 0.10),
                bg_surface: hsl_to_color(h, 0.17, 0.135),
                bg_elevated: hsl_to_color(h, 0.18, 0.19),
                bg_hover: hsl_to_color(h, 0.19, 0.24),
                bg_active: hsl_to_color(h, 0.20, 0.29),
                border_subtle: hsl_to_color(h, 0.35, 0.85).with_alpha(0.11),
                border_strong: hsl_to_color(h, 0.35, 0.85).with_alpha(0.22),
                accent,
                accent_hover,
                accent_secondary,
                accent_mint,
                accent_peach,
                accent_sky,
                on_accent: hsl_to_color(h, 0.24, 0.11),
                text_primary: hsl_to_color(h, 0.25, 0.94),
                text_secondary: hsl_to_color(h, 0.18, 0.72),
                text_muted: hsl_to_color(h, 0.15, 0.52),
                success: accent_mint,
                warning: accent_peach,
                danger,
                danger_hover: danger.lerp(Color::WHITE, 0.12),
            }
        } else {
            Palette {
                bg_base: hsl_to_color(h, 0.30, 0.96),
                bg_surface: hsl_to_color(h, 0.28, 0.985),
                bg_elevated: Color::WHITE,
                bg_hover: hsl_to_color(h, 0.28, 0.925),
                bg_active: hsl_to_color(h, 0.30, 0.885),
                border_subtle: hsl_to_color(h, 0.24, 0.26).with_alpha(0.11),
                border_strong: hsl_to_color(h, 0.24, 0.26).with_alpha(0.21),
                accent,
                accent_hover,
                accent_secondary,
                accent_mint,
                accent_peach,
                accent_sky,
                on_accent: Color::WHITE,
                text_primary: hsl_to_color(h, 0.24, 0.18),
                text_secondary: hsl_to_color(h, 0.18, 0.39),
                text_muted: hsl_to_color(h, 0.16, 0.56),
                success: accent_mint,
                warning: accent_peach,
                danger,
                danger_hover: danger.lerp(Color::BLACK, 0.10),
            }
        };

        Self {
            is_dark,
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
                titlebar_height: 48.0,
                border_width: 1.0,
                border_focused: accent.with_alpha(0.54),
                border_unfocused: palette.border_subtle,
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Deep slate dark theme with electric violet-cyan accent.
    pub fn obsidian() -> Self {
        Self {
            is_dark: true,
            palette: Palette {
                bg_base: Color::hex(0x0B0E14),
                bg_surface: Color::hex(0x121722),
                bg_elevated: Color::hex(0x1A2130),
                bg_hover: Color::hex(0x232C40),
                bg_active: Color::hex(0x2C3750),
                border_subtle: Color::hexa(0xFFFFFF18),
                border_strong: Color::hexa(0xFFFFFF33),
                accent: Color::hex(0x7C5CFF),
                accent_hover: Color::hex(0x9075FF),
                accent_secondary: Color::hex(0x2DD4BF),
                accent_mint: Color::hex(0x22C55E),
                accent_peach: Color::hex(0xF59E0B),
                accent_sky: Color::hex(0x38BDF8),
                on_accent: Color::WHITE,
                text_primary: Color::hex(0xF1F5F9),
                text_secondary: Color::hex(0x94A3B8),
                text_muted: Color::hex(0x64748B),
                success: Color::hex(0x22C55E),
                warning: Color::hex(0xF59E0B),
                danger: Color::hex(0xEF4444),
                danger_hover: Color::hex(0xF87171),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_DARK,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 40.0,
                border_width: 1.5,
                border_focused: Color::hexa(0x7C5CFF99),
                border_unfocused: Color::hexa(0xFFFFFF22),
                corner_radius: 10.0,
                resize_grip: 7.0,
            },
        }
    }

    /// Crisp frosted light theme with arctic blue accents.
    pub fn glacier() -> Self {
        Self {
            is_dark: false,
            palette: Palette {
                bg_base: Color::hex(0xEEF2F7),
                bg_surface: Color::hex(0xFFFFFF),
                bg_elevated: Color::hex(0xF8FAFC),
                bg_hover: Color::hex(0xE2E8F0),
                bg_active: Color::hex(0xCBD5E1),
                border_subtle: Color::hexa(0x0F172A18),
                border_strong: Color::hexa(0x0F172A33),
                accent: Color::hex(0x2563EB),
                accent_hover: Color::hex(0x1D4ED8),
                accent_secondary: Color::hex(0x06B6D4),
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
                border_width: 1.5,
                border_focused: Color::hexa(0x2563EB88),
                border_unfocused: Color::hexa(0x0F172A22),
                corner_radius: 10.0,
                resize_grip: 7.0,
            },
        }
    }

    /// Warm carbon-and-amber theme with high-energy coral glow.
    pub fn ember() -> Self {
        Self {
            is_dark: true,
            palette: Palette {
                bg_base: Color::hex(0x120E0D),
                bg_surface: Color::hex(0x1C1513),
                bg_elevated: Color::hex(0x271D1A),
                bg_hover: Color::hex(0x352723),
                bg_active: Color::hex(0x45322D),
                border_subtle: Color::hexa(0xFFE4D61A),
                border_strong: Color::hexa(0xFFE4D638),
                accent: Color::hex(0xFF6B35),
                accent_hover: Color::hex(0xFF8355),
                accent_secondary: Color::hex(0xFBBF24),
                accent_mint: Color::hex(0x22C55E),
                accent_peach: Color::hex(0xFBBF24),
                accent_sky: Color::hex(0x38BDF8),
                on_accent: Color::hex(0x120E0D),
                text_primary: Color::hex(0xFFF7ED),
                text_secondary: Color::hex(0xC7ADA3),
                text_muted: Color::hex(0x8C736A),
                success: Color::hex(0x22C55E),
                warning: Color::hex(0xFBBF24),
                danger: Color::hex(0xF43F5E),
                danger_hover: Color::hex(0xFB7185),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            typography: DEFAULT_TYPOGRAPHY,
            elevation: DEFAULT_ELEVATION_DARK,
            motion: DEFAULT_MOTION,
            chrome: ChromeTokens {
                titlebar_height: 40.0,
                border_width: 1.5,
                border_focused: Color::hexa(0xFF6B35A0),
                border_unfocused: Color::hexa(0xFFE4D622),
                corner_radius: 10.0,
                resize_grip: 7.0,
            },
        }
    }

    /// Exports all `.tess` `theme.*` color tokens from this single `Theme` source of truth.
    pub fn to_tess_tokens(&self) -> [(&'static str, Color); 30] {
        let p = &self.palette;
        let surface_mid = if self.is_dark {
            p.bg_surface.lerp(p.bg_elevated, 0.45)
        } else {
            p.bg_base.lerp(p.bg_surface, 0.55)
        };
        let surface_alt = if self.is_dark {
            p.bg_base.lerp(p.bg_surface, 0.6)
        } else {
            p.bg_base.lerp(p.bg_hover, 0.35)
        };
        let code_bg = if self.is_dark {
            p.bg_base.lerp(Color::BLACK, 0.22)
        } else {
            p.bg_base.lerp(p.bg_surface, 0.42)
        };
        [
            ("theme.void", p.bg_base),
            ("theme.base", p.bg_base),
            ("theme.panel", p.bg_surface),
            ("theme.surface", surface_mid),
            ("theme.surface_alt", surface_alt),
            ("theme.code_bg", code_bg),
            ("theme.card", p.bg_elevated),
            ("theme.hover", p.bg_hover),
            ("theme.active", p.bg_active),
            ("theme.border", p.border_subtle),
            ("theme.border_strong", p.border_strong),
            ("theme.text", p.text_primary),
            ("theme.text_soft", p.text_secondary),
            ("theme.text_muted", p.text_muted),
            ("theme.primary", p.accent),
            ("theme.primary_hover", p.accent_hover),
            (
                "theme.primary_dim",
                p.accent.with_alpha(if self.is_dark { 0.15 } else { 0.12 }),
            ),
            (
                "theme.primary_border",
                p.accent.with_alpha(if self.is_dark { 0.52 } else { 0.42 }),
            ),
            (
                "theme.focus",
                p.accent.with_alpha(if self.is_dark { 0.58 } else { 0.46 }),
            ),
            ("theme.accent", p.accent_secondary),
            ("theme.accent_mint", p.accent_mint),
            ("theme.accent_peach", p.accent_peach),
            ("theme.accent_sky", p.accent_sky),
            ("theme.on_primary", p.on_accent),
            ("theme.ok", p.success),
            ("theme.warn", p.warning),
            ("theme.info", p.accent_sky),
            ("theme.danger", p.danger),
            ("theme.danger_hover", p.danger_hover),
            ("theme.transparent", Color::TRANSPARENT),
        ]
    }

    /// Smoothly interpolate between two themes (great for spring-driven theme transitions).
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            is_dark: if t < 0.5 { self.is_dark } else { other.is_dark },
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

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d.abs() < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - r).abs() < 1e-5 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-5 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (h, s, l)
}

fn hsl_to_color(h: f32, s: f32, l: f32) -> Color {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c * 0.5;
    let (r, g, b) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color::rgb(r + m, g + m, b + m)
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
    fn default_theme_is_bright_pastel_with_strong_readability() {
        let t = Theme::default();
        assert!(!t.is_dark);
        let text_on_card = contrast_ratio(t.palette.text_primary, t.palette.bg_elevated);
        let text_on_base = contrast_ratio(t.palette.text_primary, t.palette.bg_base);
        let soft_on_card = contrast_ratio(t.palette.text_secondary, t.palette.bg_elevated);
        assert!(text_on_card >= 10.0, "text_on_card={text_on_card}");
        assert!(text_on_base >= 9.0, "text_on_base={text_on_base}");
        assert!(soft_on_card >= 5.0, "soft_on_card={soft_on_card}");
    }

    #[test]
    fn all_pastel_presets_meet_contrast_and_export_tokens() {
        let themes = [
            Theme::pastel_atelier(),
            Theme::pastel_blossom(),
            Theme::pastel_matcha(),
            Theme::pastel_lavender(),
            Theme::pastel_rose(),
            Theme::pastel_mint(),
            Theme::from_seed_pastel(Color::hex(0x6FA8FF), false),
            Theme::from_seed_pastel(Color::hex(0xFAB387), true),
        ];
        for t in themes {
            let cr = contrast_ratio(t.palette.text_primary, t.palette.bg_surface);
            assert!(cr >= 8.0, "Low primary contrast {cr:.2} for is_dark={}", t.is_dark);
            let tokens = t.to_tess_tokens();
            assert_eq!(tokens.len(), 30);
        }
    }

    #[test]
    fn theme_lerp_interpolates_smoothly() {
        let a = Theme::pastel_atelier();
        let b = Theme::pastel_lavender();
        let mid = a.lerp(&b, 0.5);
        assert!((mid.elevation.card_highlight - 0.04).abs() < 0.001);
        assert!(mid.is_dark);
    }
}
