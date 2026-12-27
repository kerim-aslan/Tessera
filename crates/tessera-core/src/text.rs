//! Shared font categories and text measurement contracts for layout and rendering.

use crate::Size;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontKind {
    #[default]
    Regular,
    Bold,
    Mono,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextMetrics {
    pub size: Size,
    pub ascent: f32,
    pub line_height: f32,
    pub line_count: usize,
}

/// Implemented by the rendering font engine so the UI layout engine can measure
/// exact single-line widths, word-wrapped heights, and caret hit-test positions.
pub trait TextMeasurer {
    fn measure_width(&self, kind: FontKind, text: &str, logical_size: f32) -> f32;

    fn ascent(&self, _kind: FontKind, logical_size: f32) -> f32 {
        logical_size * 0.8
    }

    fn measure_text(
        &self,
        kind: FontKind,
        text: &str,
        logical_size: f32,
        max_width: Option<f32>,
    ) -> TextMetrics {
        let line_height = (logical_size * 1.42).round().max(logical_size + 2.0);
        let ascent = self.ascent(kind, logical_size);
        if text.is_empty() {
            return TextMetrics {
                size: Size::new(0.0, line_height),
                ascent,
                line_height,
                line_count: 1,
            };
        }

        let Some(max_w) = max_width.filter(|&w| w > 4.0) else {
            let mut max_line_w = 0.0f32;
            let mut lines = 0usize;
            for line in text.split('\n') {
                max_line_w = max_line_w.max(self.measure_width(kind, line, logical_size));
                lines += 1;
            }
            let line_count = lines.max(1);
            return TextMetrics {
                size: Size::new(max_line_w, line_count as f32 * line_height),
                ascent,
                line_height,
                line_count,
            };
        };

        let mut max_line_w = 0.0f32;
        let mut lines = 0usize;
        for paragraph in text.split('\n') {
            if paragraph.trim().is_empty() {
                lines += 1;
                continue;
            }
            let mut current = String::new();
            for word in paragraph.split_whitespace() {
                let candidate = if current.is_empty() {
                    word.to_string()
                } else {
                    format!("{current} {word}")
                };
                let cand_w = self.measure_width(kind, &candidate, logical_size);
                if !current.is_empty() && cand_w > max_w {
                    max_line_w = max_line_w.max(self.measure_width(kind, &current, logical_size));
                    lines += 1;
                    current = word.to_string();
                } else {
                    current = candidate;
                }
            }
            if !current.is_empty() {
                max_line_w = max_line_w.max(self.measure_width(kind, &current, logical_size));
                lines += 1;
            }
        }
        let line_count = lines.max(1);
        TextMetrics {
            size: Size::new(max_line_w.min(max_w), line_count as f32 * line_height),
            ascent,
            line_height,
            line_count,
        }
    }

    /// Maps a local horizontal offset (in logical pixels from text start) to a character index.
    fn hit_test_x(&self, kind: FontKind, text: &str, logical_size: f32, local_x: f32) -> usize {
        if local_x <= 0.0 {
            return 0;
        }
        let mut prefix = String::new();
        let mut prev_w = 0.0f32;
        for (idx, ch) in text.chars().enumerate() {
            prefix.push(ch);
            let next_w = self.measure_width(kind, &prefix, logical_size);
            let mid = (prev_w + next_w) * 0.5;
            if local_x < mid {
                return idx;
            }
            prev_w = next_w;
        }
        text.chars().count()
    }
}

/// Deterministic fallback measurer used in headless tests when no GPU font atlas is present.
#[derive(Debug, Clone, Copy, Default)]
pub struct FallbackTextMeasurer;

impl TextMeasurer for FallbackTextMeasurer {
    fn measure_width(&self, _kind: FontKind, text: &str, logical_size: f32) -> f32 {
        text.chars().count() as f32 * logical_size * 0.56
    }
}
