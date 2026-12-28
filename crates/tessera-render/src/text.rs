//! Lightweight pure-Rust single-channel (R8) glyph atlas powered by `fontdue`.
//!
//! Loads system fonts on Windows (`Segoe UI`, `Segoe UI Semibold`, `Consolas`),
//! implements `tessera_core::TextMeasurer` for exact layout sizing, and avoids
//! mid-frame eviction by resetting only at frame boundaries.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use fontdue::{Font, FontSettings};
pub use tessera_core::FontKind;
use tessera_core::TextMeasurer;

/// 2048x2048 single-channel R8 atlas (4 MB total, 4x glyph capacity of RGBA8 1024x1024).
pub const ATLAS_SIZE: u32 = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphKey {
    kind: FontKind,
    ch: char,
    px_tenths: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct GlyphInfo {
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub offset_x: f32,
    pub offset_y: f32,
    pub width: f32,
    pub height: f32,
    pub advance: f32,
}

pub struct FontAtlas {
    regular: Option<Font>,
    bold: Option<Font>,
    mono: Option<Font>,
    cache: HashMap<GlyphKey, GlyphInfo>,
    /// Fast ASCII advance-width table per `(FontKind, px_tenths)` to eliminate repeated fontdue lookups.
    ascii_advances: RefCell<HashMap<(FontKind, u32), [f32; 128]>>,
    /// Non-ASCII advance-width cache per `(FontKind, px_tenths, char)`.
    unicode_advances: RefCell<HashMap<(FontKind, u32, char), f32>>,
    /// Cached line ascent per `(FontKind, px_tenths)`.
    ascent_cache: RefCell<HashMap<(FontKind, u32), f32>>,
    /// Single-channel R8 coverage pixels (1 byte per pixel).
    pixels: Vec<u8>,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    dirty: bool,
    full_flag: bool,
}

impl Default for FontAtlas {
    fn default() -> Self {
        Self::new()
    }
}

impl FontAtlas {
    pub fn new() -> Self {
        let (regular, bold, mono) = std::thread::scope(|s| {
            let h_reg = s.spawn(|| load_system_font("segoeui.ttf"));
            let h_bold = s.spawn(|| {
                load_system_font("seguisb.ttf").or_else(|| load_system_font("segoeuib.ttf"))
            });
            let h_mono = s.spawn(|| load_system_font("consola.ttf"));
            (
                h_reg.join().ok().flatten(),
                h_bold.join().ok().flatten(),
                h_mono.join().ok().flatten(),
            )
        });
        Self {
            regular,
            bold,
            mono,
            cache: HashMap::with_capacity(512),
            ascii_advances: RefCell::new(HashMap::with_capacity(32)),
            unicode_advances: RefCell::new(HashMap::with_capacity(128)),
            ascent_cache: RefCell::new(HashMap::with_capacity(32)),
            pixels: vec![0u8; (ATLAS_SIZE * ATLAS_SIZE) as usize],
            cursor_x: 1,
            cursor_y: 1,
            row_height: 0,
            dirty: false,
            full_flag: false,
        }
    }

    /// Allows applications to register custom TTF/OTF font bytes at runtime.
    pub fn load_font_bytes(&mut self, kind: FontKind, bytes: &[u8]) -> Result<(), String> {
        let settings = FontSettings {
            load_substitutions: false,
            ..FontSettings::default()
        };
        let font = Font::from_bytes(bytes, settings).map_err(|e| e.to_string())?;
        match kind {
            FontKind::Regular => self.regular = Some(font),
            FontKind::Bold => self.bold = Some(font),
            FontKind::Mono => self.mono = Some(font),
        }
        self.reset_atlas();
        Ok(())
    }

    /// Resets the atlas safely at the start of a frame if it neared capacity on the previous frame.
    /// Prevents mid-frame UV invalidation of already-recorded draw commands.
    pub fn prepare_for_frame(&mut self) {
        if self.full_flag || self.cursor_y > (ATLAS_SIZE * 85) / 100 {
            self.reset_atlas();
        }
    }

    fn reset_atlas(&mut self) {
        self.cache.clear();
        self.ascii_advances.borrow_mut().clear();
        self.unicode_advances.borrow_mut().clear();
        self.ascent_cache.borrow_mut().clear();
        self.pixels.fill(0);
        self.cursor_x = 1;
        self.cursor_y = 1;
        self.row_height = 0;
        self.dirty = true;
        self.full_flag = false;
    }

    pub fn has_fonts(&self) -> bool {
        self.regular.is_some() || self.bold.is_some() || self.mono.is_some()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn take_pixels_if_dirty(&mut self) -> Option<&[u8]> {
        if self.dirty {
            self.dirty = false;
            Some(&self.pixels)
        } else {
            None
        }
    }

    fn font_for(&self, kind: FontKind) -> Option<&Font> {
        match kind {
            FontKind::Regular => self.regular.as_ref().or(self.bold.as_ref()),
            FontKind::Bold => self.bold.as_ref().or(self.regular.as_ref()),
            FontKind::Mono => self.mono.as_ref().or(self.regular.as_ref()),
        }
    }

    /// Returns the cached or newly rasterized glyph metrics in physical pixels.
    pub fn glyph(&mut self, kind: FontKind, ch: char, px_size: f32) -> Option<GlyphInfo> {
        let px_size = px_size.clamp(6.0, 96.0);
        let key = GlyphKey {
            kind,
            ch,
            px_tenths: (px_size * 10.0).round() as u32,
        };
        if let Some(&info) = self.cache.get(&key) {
            return Some(info);
        }

        let font = self.font_for(kind)?;
        let (metrics, bitmap) = font.rasterize(ch, px_size);
        let gw = metrics.width as u32;
        let gh = metrics.height as u32;

        if gw == 0 || gh == 0 {
            let info = GlyphInfo {
                uv_min: [0.0, 0.0],
                uv_max: [0.0, 0.0],
                offset_x: metrics.xmin as f32,
                offset_y: -(metrics.ymin as f32 + metrics.height as f32),
                width: 0.0,
                height: 0.0,
                advance: metrics.advance_width,
            };
            self.cache.insert(key, info);
            return Some(info);
        }

        if self.cursor_x + gw + 1 >= ATLAS_SIZE {
            self.cursor_x = 1;
            self.cursor_y += self.row_height + 1;
            self.row_height = 0;
        }
        if self.cursor_y + gh + 1 >= ATLAS_SIZE {
            // Defer reset to the start of the next frame so current-frame draw commands stay valid.
            self.full_flag = true;
            return None;
        }

        let ox = self.cursor_x;
        let oy = self.cursor_y;
        for y in 0..gh {
            let src_row = (y * gw) as usize;
            let dst_row = ((oy + y) * ATLAS_SIZE + ox) as usize;
            self.pixels[dst_row..dst_row + gw as usize]
                .copy_from_slice(&bitmap[src_row..src_row + gw as usize]);
        }

        self.cursor_x += gw + 1;
        self.row_height = self.row_height.max(gh);
        self.dirty = true;

        let inv = 1.0 / ATLAS_SIZE as f32;
        let info = GlyphInfo {
            uv_min: [ox as f32 * inv, oy as f32 * inv],
            uv_max: [(ox + gw) as f32 * inv, (oy + gh) as f32 * inv],
            offset_x: metrics.xmin as f32,
            offset_y: -(metrics.ymin as f32 + metrics.height as f32),
            width: gw as f32,
            height: gh as f32,
            advance: metrics.advance_width,
        };
        self.cache.insert(key, info);
        Some(info)
    }

    /// Measures text advance width in logical pixels using cached ASCII/Unicode advance tables.
    pub fn measure_width(&self, kind: FontKind, text: &str, logical_size: f32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let Some(font) = self.font_for(kind) else {
            return text.chars().count() as f32 * logical_size * 0.56;
        };
        let px_tenths = (logical_size.clamp(4.0, 128.0) * 10.0).round() as u32;
        let table_key = (kind, px_tenths);
        let mut ascii_map = self.ascii_advances.borrow_mut();
        let ascii_table = ascii_map.entry(table_key).or_insert_with(|| {
            let mut tbl = [0.0f32; 128];
            for (code, slot) in tbl.iter_mut().enumerate() {
                *slot = font.metrics(code as u8 as char, logical_size).advance_width;
            }
            tbl
        });

        let mut total = 0.0f32;
        let mut unicode_map = None;
        for ch in text.chars() {
            let code = ch as u32;
            if code < 128 {
                total += ascii_table[code as usize];
            } else {
                let umap = unicode_map.get_or_insert_with(|| self.unicode_advances.borrow_mut());
                let adv = *umap
                    .entry((kind, px_tenths, ch))
                    .or_insert_with(|| font.metrics(ch, logical_size).advance_width);
                total += adv;
            }
        }
        total
    }

    /// Returns cached line ascent for vertical centering / top-left placement.
    pub fn ascent(&self, kind: FontKind, logical_size: f32) -> f32 {
        let Some(font) = self.font_for(kind) else {
            return logical_size * 0.8;
        };
        let px_tenths = (logical_size.clamp(4.0, 128.0) * 10.0).round() as u32;
        let mut cache = self.ascent_cache.borrow_mut();
        *cache.entry((kind, px_tenths)).or_insert_with(|| {
            font.horizontal_line_metrics(logical_size)
                .map(|m| m.ascent)
                .unwrap_or(logical_size * 0.8)
        })
    }
}

impl TextMeasurer for FontAtlas {
    fn measure_width(&self, kind: FontKind, text: &str, logical_size: f32) -> f32 {
        FontAtlas::measure_width(self, kind, text, logical_size)
    }

    fn ascent(&self, kind: FontKind, logical_size: f32) -> f32 {
        FontAtlas::ascent(self, kind, logical_size)
    }
}

fn load_system_font(file: &str) -> Option<Font> {
    let settings = FontSettings {
        load_substitutions: false,
        ..FontSettings::default()
    };
    if let Some(dir) = std::env::var_os("WINDIR") {
        let path = Path::new(&dir).join("Fonts").join(file);
        if let Ok(bytes) = std::fs::read(path) {
            if let Ok(font) = Font::from_bytes(bytes, settings) {
                return Some(font);
            }
        }
    }
    // Cross-platform fallback paths (Linux / macOS)
    let fallbacks = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/System/Library/Fonts/SFNS.ttf",
    ];
    for path in fallbacks {
        if let Ok(bytes) = std::fs::read(path) {
            if let Ok(font) = Font::from_bytes(bytes, settings) {
                return Some(font);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_text_measurement_is_consistent_for_ascii_and_turkish_utf8() {
        let atlas = FontAtlas::new();
        let sample = "Tessera Parlak Pastel — ğüşıöç 120 FPS";
        let w1 = atlas.measure_width(FontKind::Regular, sample, 13.0);
        let w2 = atlas.measure_width(FontKind::Regular, sample, 13.0);
        assert!((w1 - w2).abs() < 1e-4);
        assert!(w1 > 50.0);
        assert_eq!(atlas.measure_width(FontKind::Mono, "", 12.0), 0.0);
        let asc1 = atlas.ascent(FontKind::Bold, 14.0);
        let asc2 = atlas.ascent(FontKind::Bold, 14.0);
        assert!((asc1 - asc2).abs() < 1e-4);
    }
}
