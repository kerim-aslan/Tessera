//! Fine-grained reactive signal store (`Bindings`), unified `tessera-theme` integration,
//! and action events bridging Rust and `.tess`.

use std::collections::{HashMap, VecDeque};

use tessera_core::{Color, CornerRadius};
use tessera_render::TextureId;
use tessera_theme::Theme;

/// Dynamically typed value exchanged between Rust state and `.tess` expressions.
#[derive(Debug, Clone, PartialEq)]
pub enum UiValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Color(Color),
    Tuple(Vec<UiValue>),
    List(Vec<HashMap<String, UiValue>>),
    Texture(TextureId),
}

impl UiValue {
    pub fn as_bool(&self) -> bool {
        match self {
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0,
            Self::String(s) => !s.is_empty(),
            Self::List(l) => !l.is_empty(),
            Self::Null => false,
            _ => true,
        }
    }

    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Number(n) => Some(*n as f32),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn to_display_string(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => {
                if (n.fract()).abs() < 1e-6 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n:.2}")
                }
            }
            Self::String(s) => s.clone(),
            Self::Color(c) => format!(
                "#{:02X}{:02X}{:02X}",
                (c.r * 255.0).round() as u8,
                (c.g * 255.0).round() as u8,
                (c.b * 255.0).round() as u8
            ),
            Self::Tuple(_) | Self::List(_) | Self::Texture(_) => String::new(),
        }
    }

    pub fn as_color(&self) -> Option<Color> {
        match self {
            Self::Color(c) => Some(*c),
            Self::String(s) => parse_hex_color(s),
            _ => None,
        }
    }

    pub fn as_tuple2(&self) -> Option<(f32, f32)> {
        match self {
            Self::Tuple(v) if v.len() >= 2 => Some((v[0].as_f32()?, v[1].as_f32()?)),
            Self::Number(n) => Some((*n as f32, *n as f32)),
            _ => None,
        }
    }

    pub fn as_corner_radius(&self) -> Option<CornerRadius> {
        match self {
            Self::Number(n) => Some(CornerRadius::all(*n as f32)),
            Self::Tuple(v) if v.len() == 4 => Some(CornerRadius::new(
                v[0].as_f32()?,
                v[1].as_f32()?,
                v[2].as_f32()?,
                v[3].as_f32()?,
            )),
            Self::Tuple(v) if v.len() == 2 => {
                let top = v[0].as_f32()?;
                let bottom = v[1].as_f32()?;
                Some(CornerRadius::new(top, top, bottom, bottom))
            }
            _ => None,
        }
    }

    pub fn as_texture(&self) -> Option<TextureId> {
        match self {
            Self::Texture(id) => Some(*id),
            _ => None,
        }
    }
}

/// Parses `#RGB`, `#RRGGBB`, or `#RRGGBBAA` into a `Color`.
pub fn parse_hex_color(raw: &str) -> Option<Color> {
    let trimmed = raw.trim();
    let s = trimmed.strip_prefix('#')?;
    if !s.is_ascii() {
        return None;
    }
    match s.len() {
        3 => {
            let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
            Some(Color::from_rgb8(r, g, b))
        }
        6 => {
            let v = u32::from_str_radix(s, 16).ok()?;
            Some(Color::hex(v))
        }
        8 => {
            let v = u32::from_str_radix(s, 16).ok()?;
            Some(Color::hexa(v))
        }
        _ => None,
    }
}

/// Event emitted from `.tess` (`on_click: app.save()`, `on_change: app.set_brush(...)`) to Rust.
#[derive(Debug, Clone)]
pub struct ActionEvent {
    pub name: String,
    pub args: Vec<UiValue>,
}

impl ActionEvent {
    pub fn arg_str(&self, idx: usize) -> Option<&str> {
        self.args.get(idx).and_then(UiValue::as_str)
    }

    pub fn arg_f32(&self, idx: usize) -> Option<f32> {
        self.args.get(idx).and_then(UiValue::as_f32)
    }

    pub fn arg_usize(&self, idx: usize) -> Option<usize> {
        self.args
            .get(idx)
            .and_then(UiValue::as_f64)
            .map(|n| n.max(0.0).round() as usize)
    }

    pub fn arg_bool(&self, idx: usize) -> Option<bool> {
        self.args.get(idx).map(UiValue::as_bool)
    }
}

const CHANGE_LOG_CAPACITY: usize = 512;

/// Fine-grained reactive signal store exposed to `.tess` expressions (`app.*`, `theme.*`).
///
/// Tracks per-key mutation versions in a bounded change log so `TessRuntime` can sync ONLY
/// the exact `NodeId`s subscribed to keys that actually changed (`O(changed)` instead of `O(tree)`).
#[derive(Debug, Clone)]
pub struct Bindings {
    values: HashMap<String, UiValue>,
    theme: Theme,
    version: u64,
    theme_version: u64,
    /// Ordered ring of `(version, key)` mutations for lock-free fine-grained delta sync.
    change_log: VecDeque<(u64, String)>,
}

impl Default for Bindings {
    fn default() -> Self {
        Self::new()
    }
}

impl Bindings {
    pub fn new() -> Self {
        let default_theme = Theme::default();
        let mut b = Self {
            values: HashMap::with_capacity(64),
            theme: default_theme,
            version: 0,
            theme_version: 0,
            change_log: VecDeque::with_capacity(64),
        };
        b.apply_theme(default_theme);
        b
    }

    /// Applies a `tessera_theme::Theme` as the single source of truth for all `theme.*` tokens.
    pub fn apply_theme(&mut self, theme: Theme) {
        self.theme = theme;
        for (key, color) in theme.to_tess_tokens() {
            self.set_color(key, color);
        }
        for (key, num) in theme.to_tess_scalar_tokens() {
            self.set_num(key, num);
        }
        self.theme_version = self.theme_version.wrapping_add(1);
    }

    /// Generates and applies a theme from the OS accent color and light/dark mode.
    /// `pastel_filter` defaults to `true` (OKLCH matte pastel); set `false` for raw OS accent.
    pub fn apply_system_appearance(&mut self, accent: Color, is_dark: bool, pastel_filter: bool) {
        let mut next = Theme::from_system_color(accent, is_dark, pastel_filter);
        next.density = self.theme.density;
        next.reduced_motion = self.theme.reduced_motion;
        next.reveal_light_default = self.theme.reveal_light_default;
        self.apply_theme(next);
    }

    /// Applies a named built-in theme preset (`porcelain`, `sage`, `clay`, `rose`, `dusk`, `obsidian`, ...).
    pub fn apply_theme_by_name(
        &mut self,
        name: &str,
        system_accent: Color,
        system_dark: bool,
        pastel_filter: bool,
    ) {
        let mut next = Theme::from_name(name, system_accent, system_dark, pastel_filter);
        next.density = self.theme.density;
        next.reduced_motion = self.theme.reduced_motion;
        next.reveal_light_default = self.theme.reveal_light_default;
        self.apply_theme(next);
    }

    pub fn apply_pastel_clay(&mut self) {
        self.apply_theme(Theme::pastel_clay());
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn theme_version(&self) -> u64 {
        self.theme_version
    }

    pub fn apply_pastel_atelier(&mut self) {
        self.apply_theme(Theme::pastel_atelier());
    }

    pub fn apply_pastel_blossom(&mut self) {
        self.apply_theme(Theme::pastel_blossom());
    }

    pub fn apply_pastel_matcha(&mut self) {
        self.apply_theme(Theme::pastel_matcha());
    }

    pub fn apply_pastel_lavender(&mut self) {
        self.apply_theme(Theme::pastel_lavender());
    }

    pub fn apply_pastel_rose(&mut self) {
        self.apply_theme(Theme::pastel_rose());
    }

    pub fn apply_pastel_light(&mut self) {
        self.apply_theme(Theme::pastel_light());
    }

    pub fn apply_pastel_mint(&mut self) {
        self.apply_theme(Theme::pastel_mint());
    }

    pub fn apply_seed_pastel(&mut self, seed: Color, is_dark: bool) {
        self.apply_theme(Theme::from_seed_pastel(seed, is_dark));
    }

    pub fn apply_matte_studio_theme(&mut self) {
        self.apply_pastel_lavender();
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// Returns the list of keys mutated since `since_version`, or `None` if a full sync is required
    /// (e.g., initial sync or more than `CHANGE_LOG_CAPACITY` mutations occurred since last sync).
    pub fn changed_keys_since(&self, since_version: u64) -> Option<Vec<&str>> {
        if since_version == self.version {
            return Some(Vec::new());
        }
        let oldest = self.change_log.front().map(|(v, _)| *v)?;
        if since_version.saturating_add(1) < oldest {
            return None;
        }
        let mut out = Vec::new();
        for (ver, key) in &self.change_log {
            if *ver > since_version {
                out.push(key.as_str());
            }
        }
        Some(out)
    }

    pub fn set(&mut self, key: impl Into<String>, value: UiValue) {
        let key = key.into();
        if self.values.get(&key) != Some(&value) {
            let is_theme_key = key.starts_with("theme.");
            self.values.insert(key.clone(), value);
            self.version = self.version.wrapping_add(1);
            if is_theme_key {
                self.theme_version = self.theme_version.wrapping_add(1);
            }
            if self.change_log.len() >= CHANGE_LOG_CAPACITY {
                self.change_log.pop_front();
            }
            self.change_log.push_back((self.version, key));
        }
    }

    pub fn set_bool(&mut self, key: impl Into<String>, val: bool) {
        self.set(key, UiValue::Bool(val));
    }

    pub fn set_num(&mut self, key: impl Into<String>, val: f64) {
        self.set(key, UiValue::Number(val));
    }

    pub fn set_str(&mut self, key: impl Into<String>, val: impl Into<String>) {
        self.set(key, UiValue::String(val.into()));
    }

    pub fn set_color(&mut self, key: impl Into<String>, val: Color) {
        self.set(key, UiValue::Color(val));
    }

    pub fn set_list(&mut self, key: impl Into<String>, list: Vec<HashMap<String, UiValue>>) {
        self.set(key, UiValue::List(list));
    }

    pub fn set_texture(&mut self, key: impl Into<String>, tex: TextureId) {
        self.set(key, UiValue::Texture(tex));
    }

    pub fn get(&self, key: &str) -> Option<&UiValue> {
        self.values.get(key)
    }
}
