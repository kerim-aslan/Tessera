//! Lightweight pure-Rust single-channel (R8) glyph atlas powered by `fontdue`.
//!
//! Loads system fonts on Windows (`Segoe UI`, `Segoe UI Semibold`, `Consolas`),
//! implements `tessera_core::TextMeasurer` for exact layout sizing, and avoids
//! mid-frame eviction by resetting only at frame boundaries.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;

use fontdue::{Font, FontSettings};
pub use tessera_core::FontKind;
use tessera_core::TextMeasurer;

/// 2048x2048 single-channel R8 atlas (4 MB total, 4x glyph capacity of RGBA8 1024x1024).
pub const ATLAS_SIZE: u32 = 2048;
const MAX_LAYOUT_CACHE_ENTRIES: usize = 2048;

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

/// Pre-positioned physical-pixel glyph quad stored inside the zero-allocation shaped-run cache.
#[derive(Debug, Clone, Copy)]
pub struct PositionedGlyph {
    pub pen_x: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub width: f32,
    pub height: f32,
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
}

/// Diagnostic counters for the zero-allocation text layout cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextCacheStats {
    pub hits: u64,
    pub misses: u64,
    pub entries: usize,
}

struct CachedWidthEntry {
    kind: FontKind,
    px_tenths: u32,
    text: String,
    width: f32,
    last_frame: u64,
}

struct CachedShapedRun {
    kind: FontKind,
    px_tenths: u32,
    text: String,
    ascent: f32,
    glyphs: Vec<PositionedGlyph>,
    last_frame: u64,
}

#[inline]
fn hash_text_key(kind: FontKind, px_tenths: u32, text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let kind_b = match kind {
        FontKind::Regular => 1u8,
        FontKind::Bold => 2u8,
        FontKind::Mono => 3u8,
    };
    h ^= kind_b as u64;
    h = h.wrapping_mul(0x0100_0000_01b3);
    for b in px_tenths.to_le_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    for &b in text.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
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
    /// Zero-allocation whole-string width cache keyed by FNV-1a hash of `(kind, px_tenths, text)`.
    width_cache: RefCell<HashMap<u64, CachedWidthEntry>>,
    /// Zero-allocation shaped glyph-run cache for `Painter::text_styled`.
    shaped_cache: HashMap<u64, CachedShapedRun>,
    frame_counter: u64,
    cache_hits: Cell<u64>,
    cache_misses: Cell<u64>,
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
            width_cache: RefCell::new(HashMap::with_capacity(256)),
            shaped_cache: HashMap::with_capacity(256),
            frame_counter: 0,
            cache_hits: Cell::new(0),
            cache_misses: Cell::new(0),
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
        self.frame_counter = self.frame_counter.wrapping_add(1);
        if self.full_flag || self.cursor_y > (ATLAS_SIZE * 85) / 100 {
            self.reset_atlas();
        }
    }

    fn reset_atlas(&mut self) {
        self.cache.clear();
        self.ascii_advances.borrow_mut().clear();
        self.unicode_advances.borrow_mut().clear();
        self.ascent_cache.borrow_mut().clear();
        self.width_cache.borrow_mut().clear();
        self.shaped_cache.clear();
        self.pixels.fill(0);
        self.cursor_x = 1;
        self.cursor_y = 1;
        self.row_height = 0;
        self.dirty = true;
        self.full_flag = false;
    }

    /// Returns diagnostic counters for the text width & shaped-run layout caches.
    pub fn text_layout_cache_stats(&self) -> TextCacheStats {
        TextCacheStats {
            hits: self.cache_hits.get(),
            misses: self.cache_misses.get(),
            entries: self.width_cache.borrow().len() + self.shaped_cache.len(),
        }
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

    /// Shapes a text run into cached physical-pixel glyph quads for zero-allocation redraws.
    /// Returns `(ascent_phys, positioned_glyphs)`.
    pub fn shape_run(
        &mut self,
        kind: FontKind,
        text: &str,
        phys_size: f32,
    ) -> Option<(f32, &[PositionedGlyph])> {
        if text.is_empty() {
            return None;
        }
        let clamped_px = phys_size.clamp(6.0, 96.0);
        let px_tenths = (clamped_px * 10.0).round() as u32;
        let key = hash_text_key(kind, px_tenths, text);
        let frame = self.frame_counter;

        let is_hit = self
            .shaped_cache
            .get(&key)
            .is_some_and(|e| e.kind == kind && e.px_tenths == px_tenths && e.text == text);
        if is_hit {
            self.cache_hits.set(self.cache_hits.get() + 1);
            let entry = self.shaped_cache.get_mut(&key)?;
            entry.last_frame = frame;
            return Some((entry.ascent, entry.glyphs.as_slice()));
        }

        self.cache_misses.set(self.cache_misses.get() + 1);
        if self.shaped_cache.len() >= MAX_LAYOUT_CACHE_ENTRIES {
            let cutoff = frame.saturating_sub(8);
            self.shaped_cache.retain(|_, v| v.last_frame >= cutoff);
            if self.shaped_cache.len() >= MAX_LAYOUT_CACHE_ENTRIES {
                self.shaped_cache.clear();
            }
        }

        let ascent = self.ascent(kind, clamped_px);
        let mut glyphs = Vec::with_capacity(text.len());
        let mut pen_x = 0.0f32;
        for ch in text.chars() {
            if let Some(g) = self.glyph(kind, ch, clamped_px) {
                if g.width > 0.0 && g.height > 0.0 {
                    glyphs.push(PositionedGlyph {
                        pen_x,
                        offset_x: g.offset_x,
                        offset_y: g.offset_y,
                        width: g.width,
                        height: g.height,
                        uv_min: g.uv_min,
                        uv_max: g.uv_max,
                    });
                }
                pen_x += g.advance;
            }
        }
        self.shaped_cache.insert(
            key,
            CachedShapedRun {
                kind,
                px_tenths,
                text: text.to_string(),
                ascent,
                glyphs,
                last_frame: frame,
            },
        );
        let entry = self.shaped_cache.get(&key)?;
        Some((entry.ascent, entry.glyphs.as_slice()))
    }

    /// Measures text advance width in logical pixels using a zero-allocation whole-string cache
    /// backed by cached ASCII/Unicode advance tables.
    pub fn measure_width(&self, kind: FontKind, text: &str, logical_size: f32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let px_tenths = (logical_size.clamp(4.0, 128.0) * 10.0).round() as u32;
        let hash = hash_text_key(kind, px_tenths, text);
        {
            let mut wcache = self.width_cache.borrow_mut();
            if let Some(entry) = wcache.get_mut(&hash) {
                if entry.kind == kind && entry.px_tenths == px_tenths && entry.text == text {
                    entry.last_frame = self.frame_counter;
                    self.cache_hits.set(self.cache_hits.get() + 1);
                    return entry.width;
                }
            }
        }

        let Some(font) = self.font_for(kind) else {
            return text.chars().count() as f32 * logical_size * 0.56;
        };
        self.cache_misses.set(self.cache_misses.get() + 1);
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
        drop(unicode_map);
        drop(ascii_map);

        let mut wcache = self.width_cache.borrow_mut();
        if wcache.len() >= MAX_LAYOUT_CACHE_ENTRIES {
            let cutoff = self.frame_counter.saturating_sub(8);
            wcache.retain(|_, v| v.last_frame >= cutoff);
            if wcache.len() >= MAX_LAYOUT_CACHE_ENTRIES {
                wcache.clear();
            }
        }
        wcache.insert(
            hash,
            CachedWidthEntry {
                kind,
                px_tenths,
                text: text.to_string(),
                width: total,
                last_frame: self.frame_counter,
            },
        );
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

    #[test]
    fn zero_alloc_text_layout_cache_hits_and_reset() {
        let mut atlas = FontAtlas::new();
        let sample = "Inspector Transform X/Y/Z — ğüşıöç";
        let _w1 = atlas.measure_width(FontKind::Regular, sample, 12.0);
        let s1 = atlas.text_layout_cache_stats();
        let _w2 = atlas.measure_width(FontKind::Regular, sample, 12.0);
        let s2 = atlas.text_layout_cache_stats();
        assert!(s2.hits > s1.hits, "expected width cache hit on repeated measure_width");
        assert_eq!(s2.misses, s1.misses);

        let before_shape = atlas.text_layout_cache_stats();
        let run1_len = atlas
            .shape_run(FontKind::Regular, sample, 12.0)
            .map(|(_, g)| g.len())
            .unwrap_or(0);
        let after_first = atlas.text_layout_cache_stats();
        let run2_len = atlas
            .shape_run(FontKind::Regular, sample, 12.0)
            .map(|(_, g)| g.len())
            .unwrap_or(0);
        let after_second = atlas.text_layout_cache_stats();
        assert_eq!(run1_len, run2_len);
        if run1_len > 0 {
            assert!(after_first.misses >= before_shape.misses);
            assert!(after_second.hits > after_first.hits);
            assert_eq!(after_second.misses, after_first.misses);
        }

        atlas.reset_atlas();
        assert_eq!(atlas.text_layout_cache_stats().entries, 0);
    }
}
