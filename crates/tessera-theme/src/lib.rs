//! Single-source design token & runtime-switchable theme system for Tessera.
//!
//! Shared directly between `tessera-ui` (`.tess` bindings) and low-level `TesseraApp` code.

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
        Self {
            display: 20.0,
            heading: 15.5,
            title: 14.0,
            body: 13.0,
            caption: 12.0,
            micro: 11.0,
        }
    }
}

impl Default for ElevationTokens {
    fn default() -> Self {
        Self {
            card_highlight: 0.09,
            button_highlight: 0.08,
            primary_highlight: 0.22,
            modal_highlight: 0.14,
            shadow_sm: 10.0,
            shadow_md: 24.0,
            shadow_lg: 48.0,
        }
    }
}

impl Default for MotionTokens {
    fn default() -> Self {
        Self {
            micro: SpringConfig::new(380.0, 28.0, 1.0),
            control: SpringConfig::new(340.0, 25.0, 1.0),
            surface: SpringConfig::new(280.0, 24.0, 1.0),
            bouncy: SpringConfig::new(320.0, 16.0, 1.0),
            gentle: SpringConfig::new(220.0, 25.0, 1.0),
            hover_lift: -1.5,
            press_scale: 0.96,
        }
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

/// Complete design token bundle. Pastel Lavender is the canonical default theme.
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
    display: 20.0,
    heading: 15.5,
    title: 14.0,
    body: 13.0,
    caption: 12.0,
    micro: 11.0,
};

const DEFAULT_ELEVATION_DARK: ElevationTokens = ElevationTokens {
    card_highlight: 0.09,
    button_highlight: 0.08,
    primary_highlight: 0.22,
    modal_highlight: 0.14,
    shadow_sm: 10.0,
    shadow_md: 24.0,
    shadow_lg: 48.0,
};

const DEFAULT_ELEVATION_LIGHT: ElevationTokens = ElevationTokens {
    card_highlight: 0.0,
    button_highlight: 0.0,
    primary_highlight: 0.16,
    modal_highlight: 0.0,
    shadow_sm: 8.0,
    shadow_md: 18.0,
    shadow_lg: 36.0,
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
    /// Modern soft-slate dark theme with Catppuccin-inspired pastel lavender accents.
    pub fn pastel_lavender() -> Self {
        Self {
            is_dark: true,
            palette: Palette {
                bg_base: Color::hex(0x11121A),
                bg_surface: Color::hex(0x181A25),
                bg_elevated: Color::hex(0x222536),
                bg_hover: Color::hex(0x2B2F44),
                bg_active: Color::hex(0x353A54),
                border_subtle: Color::hexa(0xCAD3F511),
                border_strong: Color::hexa(0xCAD3F526),
                accent: Color::hex(0xB4BEFE),
                accent_hover: Color::hex(0xC6CEFF),
                accent_secondary: Color::hex(0xF5C2E7),
                accent_mint: Color::hex(0xA6E3A1),
                accent_peach: Color::hex(0xFAB387),
                accent_sky: Color::hex(0x89DCEB),
                on_accent: Color::hex(0x181A26),
                text_primary: Color::hex(0xE8ECFC),
                text_secondary: Color::hex(0xA6ADC8),
                text_muted: Color::hex(0x6C7393),
                success: Color::hex(0xA6E3A1),
                warning: Color::hex(0xFAB387),
                danger: Color::hex(0xF38BA8),
                danger_hover: Color::hex(0xF7A3BA),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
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
                bg_base: Color::hex(0x14121C),
                bg_surface: Color::hex(0x1B1928),
                bg_elevated: Color::hex(0x262338),
                bg_hover: Color::hex(0x312D48),
                bg_active: Color::hex(0x3D3859),
                border_subtle: Color::hexa(0xE0DEF412),
                border_strong: Color::hexa(0xE0DEF428),
                accent: Color::hex(0xEBBCBA),
                accent_hover: Color::hex(0xF3CDCB),
                accent_secondary: Color::hex(0xC4A7E7),
                accent_mint: Color::hex(0x9CCFD8),
                accent_peach: Color::hex(0xF6C177),
                accent_sky: Color::hex(0x9CCFD8),
                on_accent: Color::hex(0x1E1722),
                text_primary: Color::hex(0xECEAF8),
                text_secondary: Color::hex(0xA8A3BE),
                text_muted: Color::hex(0x726C8C),
                success: Color::hex(0x9CCFD8),
                warning: Color::hex(0xF6C177),
                danger: Color::hex(0xEB6F92),
                danger_hover: Color::hex(0xF089A6),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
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
                bg_base: Color::hex(0x0F1615),
                bg_surface: Color::hex(0x16201E),
                bg_elevated: Color::hex(0x1F2D2A),
                bg_hover: Color::hex(0x283A36),
                bg_active: Color::hex(0x324843),
                border_subtle: Color::hexa(0xB8EDE312),
                border_strong: Color::hexa(0xB8EDE328),
                accent: Color::hex(0x94E2D5),
                accent_hover: Color::hex(0xACECE1),
                accent_secondary: Color::hex(0xA6E3A1),
                accent_mint: Color::hex(0xA6E3A1),
                accent_peach: Color::hex(0xF9E2AF),
                accent_sky: Color::hex(0x89DCEB),
                on_accent: Color::hex(0x0E1A18),
                text_primary: Color::hex(0xE6F4F1),
                text_secondary: Color::hex(0x9CB8B2),
                text_muted: Color::hex(0x65827C),
                success: Color::hex(0xA6E3A1),
                warning: Color::hex(0xF9E2AF),
                danger: Color::hex(0xF38BA8),
                danger_hover: Color::hex(0xF7A3BA),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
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

    /// Clean soft daylight pastel theme.
    pub fn pastel_light() -> Self {
        Self {
            is_dark: false,
            palette: Palette {
                bg_base: Color::hex(0xEDEEF5),
                bg_surface: Color::hex(0xF7F8FC),
                bg_elevated: Color::hex(0xFFFFFF),
                bg_hover: Color::hex(0xE6E9F4),
                bg_active: Color::hex(0xDCE0F0),
                border_subtle: Color::hexa(0x3B42611C),
                border_strong: Color::hexa(0x3B426136),
                accent: Color::hex(0x7C8CFF),
                accent_hover: Color::hex(0x697BF5),
                accent_secondary: Color::hex(0xEA76CB),
                accent_mint: Color::hex(0x40A02B),
                accent_peach: Color::hex(0xFE640B),
                accent_sky: Color::hex(0x04A5E5),
                on_accent: Color::hex(0xFFFFFF),
                text_primary: Color::hex(0x2B2F42),
                text_secondary: Color::hex(0x5E647F),
                text_muted: Color::hex(0x8B92AD),
                success: Color::hex(0x40A02B),
                warning: Color::hex(0xFE640B),
                danger: Color::hex(0xE64553),
                danger_hover: Color::hex(0xD63645),
            },
            radius: DEFAULT_RADIUS,
            spacing: DEFAULT_SPACING,
            chrome: ChromeTokens {
                titlebar_height: 48.0,
                border_width: 1.0,
                border_focused: Color::hexa(0x7C8CFF80),
                border_unfocused: Color::hexa(0x3B42611C),
                corner_radius: 10.0,
                resize_grip: 6.0,
            },
        }
    }

    /// Generates a complete harmonious pastel theme from a single seed color.
    pub fn from_seed_pastel(seed: Color, is_dark: bool) -> Self {
        let (h, _, _) = rgb_to_hsl(seed.r, seed.g, seed.b);
        let accent = if is_dark {
            hsl_to_color(h, 0.72, 0.78)
        } else {
            hsl_to_color(h, 0.68, 0.56)
        };
        let accent_hover = if is_dark {
            hsl_to_color(h, 0.78, 0.85)
        } else {
            hsl_to_color(h, 0.72, 0.50)
        };
        let accent_secondary =
            hsl_to_color((h + 42.0) % 360.0, 0.65, if is_dark { 0.80 } else { 0.58 });
        let accent_mint = hsl_to_color(142.0, 0.52, if is_dark { 0.76 } else { 0.44 });
        let accent_peach = hsl_to_color(24.0, 0.82, if is_dark { 0.75 } else { 0.52 });
        let accent_sky = hsl_to_color(192.0, 0.68, if is_dark { 0.74 } else { 0.46 });
        let danger = hsl_to_color(348.0, 0.76, if is_dark { 0.74 } else { 0.55 });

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
                text_muted: hsl_to_color(h, 0.15, 0.50),
                success: accent_mint,
                warning: accent_peach,
                danger,
                danger_hover: danger.lerp(Color::WHITE, 0.12),
            }
        } else {
            Palette {
                bg_base: hsl_to_color(h, 0.20, 0.95),
                bg_surface: hsl_to_color(h, 0.22, 0.98),
                bg_elevated: Color::WHITE,
                bg_hover: hsl_to_color(h, 0.22, 0.92),
                bg_active: hsl_to_color(h, 0.24, 0.88),
                border_subtle: hsl_to_color(h, 0.22, 0.30).with_alpha(0.12),
                border_strong: hsl_to_color(h, 0.22, 0.30).with_alpha(0.22),
                accent,
                accent_hover,
                accent_secondary,
                accent_mint,
                accent_peach,
                accent_sky,
                on_accent: Color::WHITE,
                text_primary: hsl_to_color(h, 0.22, 0.20),
                text_secondary: hsl_to_color(h, 0.16, 0.42),
                text_muted: hsl_to_color(h, 0.14, 0.60),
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
    pub fn to_tess_tokens(&self) -> [(&'static str, Color); 25] {
        let p = &self.palette;
        let surface_mid = p.bg_surface.lerp(p.bg_elevated, 0.45);
        [
            ("theme.void", p.bg_base),
            ("theme.base", p.bg_base),
            ("theme.panel", p.bg_surface),
            ("theme.surface", surface_mid),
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
            ("theme.primary_dim", p.accent.with_alpha(0.14)),
            ("theme.primary_border", p.accent.with_alpha(0.54)),
            ("theme.accent", p.accent_secondary),
            ("theme.accent_mint", p.accent_mint),
            ("theme.accent_peach", p.accent_peach),
            ("theme.accent_sky", p.accent_sky),
            ("theme.on_primary", p.on_accent),
            ("theme.ok", p.success),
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
            chrome: self.chrome.lerp(&other.chrome, t),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::pastel_lavender()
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
