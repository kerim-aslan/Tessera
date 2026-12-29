//! Ergonomic logical-coordinate 2D drawing API (`Painter` & `DrawList`).

use tessera_core::{Border, Color, CornerRadius, Gradient, Point, Rect, Shadow};

use crate::shader::{
    CustomShaderUniforms, LineInstance, QuadInstance, ShaderId, ShaderParams, TexturedInstance,
    NO_CLIP,
};
use crate::text::{FontAtlas, FontKind};

/// Handle to a GPU RGBA8 texture managed by `Renderer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureId(pub usize);

/// Reserved texture slot used internally for the `FontAtlas` glyph cache.
pub const FONT_ATLAS_TEXTURE_ID: TextureId = TextureId(0);

pub(crate) enum DrawCommand {
    Quad(QuadInstance),
    Line(LineInstance),
    Textured {
        texture_id: TextureId,
        instance: TexturedInstance,
    },
    CustomShader {
        shader_id: ShaderId,
        uniforms: CustomShaderUniforms,
        clip_rect: [f32; 4],
    },
}

/// Recorded sequence of GPU draw commands for a single frame.
pub struct DrawList {
    pub(crate) clear_color: Color,
    pub(crate) cursor_phys: [f32; 2],
    pub(crate) commands: Vec<DrawCommand>,
}

impl Default for DrawList {
    fn default() -> Self {
        Self::new()
    }
}

impl DrawList {
    pub fn new() -> Self {
        Self {
            clear_color: Color::BLACK,
            cursor_phys: [-10000.0, -10000.0],
            commands: Vec::with_capacity(512),
        }
    }

    pub fn clear_commands(&mut self) {
        self.commands.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }
}

/// Frame-level 2D painter operating in DPI-independent logical coordinates.
pub struct Painter<'a> {
    list: &'a mut DrawList,
    fonts: &'a mut FontAtlas,
    scale: f32,
    viewport_phys: [f32; 2],
    cursor_phys: [f32; 2],
    time: f32,
    clip_stack: Vec<[f32; 4]>,
}

impl<'a> Painter<'a> {
    pub fn new(
        list: &'a mut DrawList,
        fonts: &'a mut FontAtlas,
        viewport_phys: (u32, u32),
        scale: f32,
        cursor_logical: Point,
        time: f32,
    ) -> Self {
        list.clear_commands();
        list.cursor_phys = [cursor_logical.x * scale, cursor_logical.y * scale];
        fonts.prepare_for_frame();
        Self {
            list,
            fonts,
            scale: scale.max(1.0),
            viewport_phys: [viewport_phys.0 as f32, viewport_phys.1 as f32],
            cursor_phys: [cursor_logical.x * scale, cursor_logical.y * scale],
            time,
            clip_stack: Vec::new(),
        }
    }

    pub fn clear(&mut self, color: Color) {
        self.list.clear_color = color;
    }

    pub fn push_clip(&mut self, rect: Rect) {
        let mut r = rect.scale(self.scale).to_array();
        r[2] = r[2].max(0.0);
        r[3] = r[3].max(0.0);
        if let Some(prev) = self.clip_stack.last() {
            let x0 = r[0].max(prev[0]);
            let y0 = r[1].max(prev[1]);
            let x1 = (r[0] + r[2]).min(prev[0] + prev[2]);
            let y1 = (r[1] + r[3]).min(prev[1] + prev[3]);
            r = [x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)];
        }
        self.clip_stack.push(r);
    }

    pub fn pop_clip(&mut self) {
        self.clip_stack.pop();
    }

    fn current_clip(&self) -> [f32; 4] {
        self.clip_stack.last().copied().unwrap_or(NO_CLIP)
    }

    /// Starts building a rounded rectangle / border / gradient quad.
    pub fn quad(&mut self, rect: Rect) -> QuadBuilder<'_, 'a> {
        QuadBuilder {
            painter: self,
            rect,
            color_start: Color::WHITE,
            color_end: Color::WHITE,
            gradient_angle: 0.0,
            border: Border::NONE,
            radius: CornerRadius::ZERO,
            grain: 0.0,
            highlight: 0.0,
            reveal_alpha: 0.0,
            reveal_radius: 140.0,
        }
    }

    /// Draws a crisp anti-aliased line segment with rounded caps.
    pub fn line(&mut self, from: Point, to: Point, width: f32, color: Color) {
        let s = self.scale;
        self.list.commands.push(DrawCommand::Line(LineInstance {
            p0: [from.x * s, from.y * s],
            p1: [to.x * s, to.y * s],
            color: color.to_linear_array(),
            clip_rect: self.current_clip(),
            width: (width * s).max(1.0),
            _pad: [0.0; 3],
        }));
    }

    /// Draws an analytical GPU-blurred drop shadow for a rounded rect.
    pub fn shadow(&mut self, rect: Rect, radius: impl Into<CornerRadius>, shadow: Shadow) {
        let r = rect
            .translate(shadow.offset.x, shadow.offset.y)
            .inflate(shadow.spread);
        let radius = radius.into();
        let inst = QuadInstance {
            bounds: r.scale(self.scale).to_array(),
            clip_rect: self.current_clip(),
            color_start: shadow.color.to_linear_array(),
            color_end: shadow.color.to_linear_array(),
            border_color: [0.0; 4],
            radii: radius.scale(self.scale).to_array(),
            params: [0.0, 0.0, (shadow.blur * self.scale).max(0.5), 0.0],
            effects: [0.0; 4],
        };
        self.list.commands.push(DrawCommand::Quad(inst));
    }

    /// Draws a GPU texture inside `rect` with optional corner radius and color tint.
    pub fn texture(&mut self, id: TextureId, rect: Rect, radius: f32, tint: Color) {
        self.texture_uv(id, rect, [0.0, 0.0], [1.0, 1.0], radius, tint);
    }

    /// Draws a sub-region of a GPU texture inside `rect`.
    pub fn texture_uv(
        &mut self,
        id: TextureId,
        rect: Rect,
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        radius: f32,
        tint: Color,
    ) {
        let inst = TexturedInstance {
            bounds: rect.scale(self.scale).to_array(),
            uv_rect: [uv_min[0], uv_min[1], uv_max[0], uv_max[1]],
            tint: tint.to_linear_array(),
            clip_rect: self.current_clip(),
            extra: [radius * self.scale, 0.0, 0.0, 0.0],
        };
        self.list.commands.push(DrawCommand::Textured {
            texture_id: id,
            instance: inst,
        });
    }

    /// Measures text width in logical pixels.
    pub fn measure_text(&self, text: &str, size: f32, kind: FontKind) -> f32 {
        self.fonts.measure_width(kind, text, size)
    }

    /// Draws crisp anti-aliased text with top-left origin in logical coordinates.
    pub fn text_styled(&mut self, text: &str, pos: Point, size: f32, color: Color, kind: FontKind) {
        if text.is_empty() || color.a <= 0.001 {
            return;
        }
        let s = self.scale;
        let phys_size = size * s;
        let ascent = self.fonts.ascent(kind, size) * s;
        let mut pen_x = (pos.x * s).round();
        let baseline_y = (pos.y * s + ascent).round();
        let clip = self.current_clip();
        let tint = color.to_linear_array();

        for ch in text.chars() {
            if let Some(g) = self.fonts.glyph(kind, ch, phys_size) {
                if g.width > 0.0 && g.height > 0.0 {
                    let x = (pen_x + g.offset_x).round();
                    let y = (baseline_y + g.offset_y).round();
                    self.list.commands.push(DrawCommand::Textured {
                        texture_id: FONT_ATLAS_TEXTURE_ID,
                        instance: TexturedInstance {
                            bounds: [x, y, g.width, g.height],
                            uv_rect: [g.uv_min[0], g.uv_min[1], g.uv_max[0], g.uv_max[1]],
                            tint,
                            clip_rect: clip,
                            extra: [0.0, 1.0, 0.0, 0.0],
                        },
                    });
                }
                pen_x += g.advance;
            }
        }
    }

    pub fn text(&mut self, text: &str, pos: Point, size: f32, color: Color) {
        self.text_styled(text, pos, size, color, FontKind::Regular);
    }

    pub fn text_bold(&mut self, text: &str, pos: Point, size: f32, color: Color) {
        self.text_styled(text, pos, size, color, FontKind::Bold);
    }

    pub fn text_mono(&mut self, text: &str, pos: Point, size: f32, color: Color) {
        self.text_styled(text, pos, size, color, FontKind::Mono);
    }

    /// Draws text centered horizontally and vertically inside `rect` using exact cap-height metrics.
    pub fn text_centered(&mut self, text: &str, rect: Rect, size: f32, color: Color, kind: FontKind) {
        let w = self.fonts.measure_width(kind, text, size);
        let ascent = self.fonts.ascent(kind, size);
        let cap_h = ascent * 0.68;
        let x = rect.x + (rect.width - w) * 0.5;
        let baseline_y = rect.y + rect.height * 0.5 + cap_h * 0.5;
        let y = baseline_y - ascent;
        self.text_styled(text, Point::new(x, y), size, color, kind);
    }

    /// Draws text vertically centered and left-aligned inside `rect`.
    pub fn text_left_center(
        &mut self,
        text: &str,
        rect: Rect,
        size: f32,
        color: Color,
        kind: FontKind,
    ) {
        let ascent = self.fonts.ascent(kind, size);
        let cap_h = ascent * 0.68;
        let baseline_y = rect.y + rect.height * 0.5 + cap_h * 0.5;
        let y = baseline_y - ascent;
        self.text_styled(text, Point::new(rect.x, y), size, color, kind);
    }

    /// Draws word-wrapped text within `rect`, returning the total height consumed.
    pub fn text_wrapped(
        &mut self,
        text: &str,
        rect: Rect,
        size: f32,
        color: Color,
        kind: FontKind,
    ) -> f32 {
        if text.is_empty() || rect.width <= 4.0 {
            return 0.0;
        }
        let line_h = (size * 1.42).round();
        let max_w = rect.width;
        let mut y = rect.y;

        for paragraph in text.split('\n') {
            let mut current = String::new();
            for word in paragraph.split_whitespace() {
                let candidate = if current.is_empty() {
                    word.to_string()
                } else {
                    format!("{current} {word}")
                };
                if !current.is_empty() && self.fonts.measure_width(kind, &candidate, size) > max_w {
                    self.text_styled(&current, Point::new(rect.x, y), size, color, kind);
                    y += line_h;
                    current = word.to_string();
                } else {
                    current = candidate;
                }
            }
            if !current.is_empty() {
                self.text_styled(&current, Point::new(rect.x, y), size, color, kind);
                y += line_h;
            }
        }
        (y - rect.y).max(line_h)
    }

    /// Draws text vertically centered and right-aligned inside `rect`.
    pub fn text_right_center(
        &mut self,
        text: &str,
        rect: Rect,
        size: f32,
        color: Color,
        kind: FontKind,
    ) {
        let w = self.fonts.measure_width(kind, text, size);
        let ascent = self.fonts.ascent(kind, size);
        let cap_h = ascent * 0.68;
        let baseline_y = rect.y + rect.height * 0.5 + cap_h * 0.5;
        let y = baseline_y - ascent;
        self.text_styled(text, Point::new(rect.right() - w, y), size, color, kind);
    }

    /// Draws a custom WGSL fragment shader inside `rect` with rounded corner radii.
    pub fn custom_shader(
        &mut self,
        shader_id: ShaderId,
        rect: Rect,
        radius: impl Into<CornerRadius>,
        params: ShaderParams,
    ) {
        let clip_rect = self.current_clip();
        let uniforms = CustomShaderUniforms {
            viewport: self.viewport_phys,
            time: self.time,
            scale: self.scale,
            rect: rect.scale(self.scale).to_array(),
            radii: radius.into().scale(self.scale).to_array(),
            cursor: self.cursor_phys,
            _pad: [0.0; 2],
            params0: params.params[0],
            params1: params.params[1],
            params2: params.params[2],
            params3: params.params[3],
            clip_rect,
            _align_pad: [[0.0; 4]; 7],
        };
        self.list.commands.push(DrawCommand::CustomShader {
            shader_id,
            uniforms,
            clip_rect,
        });
    }

    /// Convenience method for drawing a solid filled rounded rect.
    pub fn fill_rounded(&mut self, rect: Rect, radius: impl Into<CornerRadius>, color: Color) {
        self.quad(rect).fill(color).radius(radius).draw();
    }

    /// Convenience method for drawing an outline-only rounded border.
    pub fn stroke_rounded(
        &mut self,
        rect: Rect,
        radius: impl Into<CornerRadius>,
        border: Border,
    ) {
        self.quad(rect)
            .fill(Color::TRANSPARENT)
            .border(border.width, border.color)
            .radius(radius)
            .draw();
    }
}

pub struct QuadBuilder<'p, 'a> {
    painter: &'p mut Painter<'a>,
    rect: Rect,
    color_start: Color,
    color_end: Color,
    gradient_angle: f32,
    border: Border,
    radius: CornerRadius,
    grain: f32,
    highlight: f32,
    reveal_alpha: f32,
    reveal_radius: f32,
}

impl<'p, 'a> QuadBuilder<'p, 'a> {
    pub fn fill(mut self, color: Color) -> Self {
        self.color_start = color;
        self.color_end = color;
        self
    }

    pub fn gradient(mut self, gradient: Gradient) -> Self {
        self.color_start = gradient.start;
        self.color_end = gradient.end;
        self.gradient_angle = gradient.angle_rad;
        self
    }

    pub fn border(mut self, width: f32, color: Color) -> Self {
        self.border = Border::new(width, color);
        self
    }

    pub fn radius(mut self, radius: impl Into<CornerRadius>) -> Self {
        self.radius = radius.into();
        self
    }

    pub fn grain(mut self, amount: f32) -> Self {
        self.grain = amount.clamp(0.0, 0.25);
        self
    }

    /// Adds a crisp curved 1px top-edge specular inner highlight (0.0..0.45).
    pub fn highlight(mut self, alpha: f32) -> Self {
        self.highlight = alpha.clamp(0.0, 0.45);
        self
    }

    /// Enables opt-in pointer-following radial reveal light (OFF by default).
    pub fn reveal_light(mut self, alpha: f32, radius_logical: f32) -> Self {
        self.reveal_alpha = alpha.clamp(0.0, 0.35);
        self.reveal_radius = radius_logical.max(40.0);
        self
    }

    pub fn draw(self) {
        let scale = self.painter.scale;
        let inst = QuadInstance {
            bounds: self.rect.scale(scale).to_array(),
            clip_rect: self.painter.current_clip(),
            color_start: self.color_start.to_linear_array(),
            color_end: self.color_end.to_linear_array(),
            border_color: self.border.color.to_linear_array(),
            radii: self.radius.scale(scale).to_array(),
            params: [self.border.width * scale, self.gradient_angle, 0.0, self.grain],
            effects: [
                self.highlight,
                self.reveal_alpha,
                self.reveal_radius * scale,
                0.0,
            ],
        };
        self.painter.list.commands.push(DrawCommand::Quad(inst));
    }
}
