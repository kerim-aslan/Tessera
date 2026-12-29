//! Built-in SDF quad shader and custom WGSL shader definitions.

use bytemuck::{Pod, Zeroable};

/// Sentinel clip rect indicating no clipping is active (`z < 0.0`).
/// A rect with `z == 0.0 || w == 0.0` represents an empty clip intersection and discards all fragments.
pub const NO_CLIP: [f32; 4] = [-1.0, -1.0, -1.0, -1.0];

/// Identifier for a registered custom WGSL shader pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ShaderId(pub(crate) usize);

/// User-supplied uniform parameters passed into custom WGSL shaders (`params0..params3`).
#[derive(Debug, Clone, Copy, Default)]
pub struct ShaderParams {
    pub params: [[f32; 4]; 4],
}

impl ShaderParams {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, slot: usize, value: [f32; 4]) -> Self {
        if slot < 4 {
            self.params[slot] = value;
        }
        self
    }
}

/// GPU global uniform buffer for the built-in SDF quad pipeline (32-byte aligned).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct QuadGlobals {
    pub viewport_size: [f32; 2],
    pub time: f32,
    pub scale_factor: f32,
    pub cursor_pos: [f32; 2],
    pub _pad: [f32; 2],
}

/// Per-instance GPU data for SDF rounded rectangles, borders, gradients, specular rim, opt-in reveal light, and shadows.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct QuadInstance {
    pub bounds: [f32; 4],
    pub clip_rect: [f32; 4],
    pub color_start: [f32; 4],
    pub color_end: [f32; 4],
    pub border_color: [f32; 4],
    pub radii: [f32; 4],
    /// `[border_width, gradient_angle, blur_sigma, grain]`
    pub params: [f32; 4],
    /// `[top_highlight_alpha, reveal_light_alpha, reveal_light_radius_phys, 0.0]`
    pub effects: [f32; 4],
}

/// Per-draw uniform block for custom WGSL shaders (aligned to 256 bytes for dynamic offsets).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct CustomShaderUniforms {
    pub viewport: [f32; 2],
    pub time: f32,
    pub scale: f32,
    pub rect: [f32; 4],
    pub radii: [f32; 4],
    pub cursor: [f32; 2],
    pub _pad: [f32; 2],
    pub params0: [f32; 4],
    pub params1: [f32; 4],
    pub params2: [f32; 4],
    pub params3: [f32; 4],
    pub clip_rect: [f32; 4],
    // Total above = 144 bytes. Pad to 256 bytes to satisfy WebGPU/DX12 minUniformBufferOffsetAlignment.
    pub _align_pad: [[f32; 4]; 7],
}

pub(crate) const SDF_QUAD_WGSL: &str = r#"
struct Globals {
    viewport_size: vec2<f32>,
    time: f32,
    scale_factor: f32,
    cursor_pos: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> globals: Globals;

struct InstanceInput {
    @location(0) bounds: vec4<f32>,
    @location(1) clip_rect: vec4<f32>,
    @location(2) color_start: vec4<f32>,
    @location(3) color_end: vec4<f32>,
    @location(4) border_color: vec4<f32>,
    @location(5) radii: vec4<f32>,
    @location(6) params: vec4<f32>,
    @location(7) effects: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) pixel_pos: vec2<f32>,
    @location(1) local_pos: vec2<f32>,
    @location(2) half_size: vec2<f32>,
    @location(3) clip_rect: vec4<f32>,
    @location(4) color_start: vec4<f32>,
    @location(5) color_end: vec4<f32>,
    @location(6) border_color: vec4<f32>,
    @location(7) radii: vec4<f32>,
    @location(8) params: vec4<f32>,
    @location(9) effects: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, inst: InstanceInput) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let unit = corners[vid];

    let blur_sigma = inst.params.z;
    let expand = select(1.0, ceil(blur_sigma * 3.0) + 2.0, blur_sigma > 0.0);

    let origin = inst.bounds.xy;
    let size = inst.bounds.zw;
    let half_size = size * 0.5;
    let center = origin + half_size;

    let expanded_origin = origin - vec2<f32>(expand);
    let expanded_size = size + vec2<f32>(expand * 2.0);
    let pixel_pos = expanded_origin + unit * expanded_size;

    let ndc = vec2<f32>(
        (pixel_pos.x / globals.viewport_size.x) * 2.0 - 1.0,
        1.0 - (pixel_pos.y / globals.viewport_size.y) * 2.0,
    );

    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.pixel_pos = pixel_pos;
    out.local_pos = pixel_pos - center;
    out.half_size = half_size;
    out.clip_rect = inst.clip_rect;
    out.color_start = inst.color_start;
    out.color_end = inst.color_end;
    out.border_color = inst.border_color;
    out.radii = inst.radii;
    out.params = inst.params;
    out.effects = inst.effects;
    return out;
}

// Signed distance to a rounded box with per-corner radii (tl, tr, br, bl).
fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, radii: vec4<f32>) -> f32 {
    let r_right = select(radii.y, radii.z, p.y > 0.0);
    let r_left  = select(radii.x, radii.w, p.y > 0.0);
    var r = select(r_left, r_right, p.x > 0.0);
    r = min(r, min(b.x, b.y));

    let q = abs(p) - b + vec2<f32>(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - r;
}

// Fast smooth error-function approximation for analytical SDF shadows.
fn erf_approx(x: f32) -> f32 {
    let s = sign(x);
    let a = abs(x);
    let t = 1.0 + (0.278393 + (0.230389 + (0.000972 + 0.078108 * a) * a) * a) * a;
    let t2 = t * t;
    return s * (1.0 - 1.0 / (t2 * t2));
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if (in.clip_rect.z >= 0.0) {
        if (in.clip_rect.z <= 0.0 || in.clip_rect.w <= 0.0
            || in.pixel_pos.x < in.clip_rect.x
            || in.pixel_pos.y < in.clip_rect.y
            || in.pixel_pos.x > in.clip_rect.x + in.clip_rect.z
            || in.pixel_pos.y > in.clip_rect.y + in.clip_rect.w) {
            discard;
        }
    }

    let dist = sd_rounded_box(in.local_pos, in.half_size, in.radii);
    let border_width = in.params.x;
    let grad_angle = in.params.y;
    let blur_sigma = in.params.z;
    let grain = in.params.w;

    // Analytical Gaussian-blurred shadow mode
    if (blur_sigma > 0.0) {
        let shadow_alpha = 0.5 * (1.0 - erf_approx(dist / (blur_sigma * 1.41421356)));
        let a = in.color_start.a * clamp(shadow_alpha, 0.0, 1.0);
        if (a <= 0.001) {
            discard;
        }
        return vec4<f32>(in.color_start.rgb, a);
    }

    // Crisp anti-aliased shape coverage
    let outer_alpha = clamp(0.5 - dist, 0.0, 1.0);
    if (outer_alpha <= 0.001) {
        discard;
    }

    // Linear gradient fill across the quad
    let safe_half = max(in.half_size, vec2<f32>(1.0));
    let norm = in.local_pos / safe_half;
    let dir = vec2<f32>(cos(grad_angle), sin(grad_angle));
    let grad_t = clamp(dot(norm, dir) * 0.5 + 0.5, 0.0, 1.0);
    var fill = mix(in.color_start, in.color_end, grad_t);

    // Optional silky micro-grain (luminance-scaled so dark surfaces never show salt-and-pepper noise)
    if (grain > 0.0 && fill.a > 0.01) {
        let p = floor(in.pixel_pos);
        let h = fract(sin(dot(p, vec2<f32>(12.9898, 78.233))) * 43758.5453);
        let lum_scale = 0.14 + dot(fill.rgb, vec3<f32>(0.299, 0.587, 0.114)) * 0.65;
        let delta = (h - 0.5) * grain * lum_scale;
        fill = vec4<f32>(clamp(fill.rgb + vec3<f32>(delta), vec3<f32>(0.0), vec3<f32>(1.0)), fill.a);
    }

    // Optional crisp 1px curved top-edge specular highlight (Linear/macOS glass-edge depth)
    let top_hl = in.effects.x;
    if (top_hl > 0.001 && fill.a > 0.05) {
        let rim_px = max(1.0, globals.scale_factor);
        let inner_band = clamp(1.0 - abs(dist + border_width + rim_px * 0.65) / rim_px, 0.0, 1.0);
        let top_mask = smoothstep(-in.half_size.y + rim_px * 5.0, -in.half_size.y, in.local_pos.y);
        let side_fade = 1.0 - smoothstep(in.half_size.x - max(in.radii.x, 8.0), in.half_size.x, abs(in.local_pos.x)) * 0.45;
        let hl = inner_band * top_mask * side_fade * top_hl;
        fill = vec4<f32>(mix(fill.rgb, vec3<f32>(1.0), hl), fill.a);
    }

    // Opt-in pointer-following reveal light (`reveal_light: true`, OFF by default -> effects.y == 0.0)
    let reveal_alpha = in.effects.y;
    if (reveal_alpha > 0.001 && fill.a > 0.02) {
        let reveal_r = max(in.effects.z, 64.0 * globals.scale_factor);
        let d_cur = length(in.pixel_pos - globals.cursor_pos);
        let radial = pow(clamp(1.0 - d_cur / reveal_r, 0.0, 1.0), 2.0);
        fill = vec4<f32>(mix(fill.rgb, vec3<f32>(1.0), radial * reveal_alpha), fill.a);
    }

    var final_col = fill;
    if (border_width > 0.0 && in.border_color.a > 0.0) {
        let inner_dist = dist + border_width;
        let border_factor = clamp(0.5 + inner_dist, 0.0, 1.0);
        let b_alpha = in.border_color.a * border_factor;
        let f_alpha = fill.a * (1.0 - border_factor);
        let out_a = b_alpha + f_alpha;
        if (out_a > 0.0001) {
            let out_rgb = (in.border_color.rgb * b_alpha + fill.rgb * f_alpha) / out_a;
            final_col = vec4<f32>(out_rgb, out_a);
        } else {
            final_col = vec4<f32>(0.0);
        }
    }

    final_col.a = final_col.a * outer_alpha;
    if (final_col.a <= 0.001) {
        discard;
    }
    return final_col;
}
"#;

/// WGSL prelude automatically prepended to user custom fragment shaders.
///
/// Users only need to provide `fn fs_main(in: ShaderInput) -> @location(0) vec4<f32>`.
/// Hardware scissor clipping is automatically applied by the renderer, and `u.clip_rect`
/// is also available inside the shader.
pub const CUSTOM_SHADER_PRELUDE: &str = r#"
struct TesseraUniforms {
    viewport: vec2<f32>,
    time: f32,
    scale: f32,
    rect: vec4<f32>,
    radii: vec4<f32>,
    cursor: vec2<f32>,
    _pad: vec2<f32>,
    params0: vec4<f32>,
    params1: vec4<f32>,
    params2: vec4<f32>,
    params3: vec4<f32>,
    clip_rect: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u: TesseraUniforms;

struct ShaderInput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local_px: vec2<f32>,
    @location(2) half_size: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> ShaderInput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let uv = corners[vid];
    let pixel = u.rect.xy + uv * u.rect.zw;
    let half_size = u.rect.zw * 0.5;
    let center = u.rect.xy + half_size;

    let ndc = vec2<f32>(
        (pixel.x / u.viewport.x) * 2.0 - 1.0,
        1.0 - (pixel.y / u.viewport.y) * 2.0,
    );

    var out: ShaderInput;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = uv;
    out.local_px = pixel - center;
    out.half_size = half_size;
    return out;
}

fn tessera_sdf_dist(in: ShaderInput) -> f32 {
    let r_right = select(u.radii.y, u.radii.z, in.local_px.y > 0.0);
    let r_left  = select(u.radii.x, u.radii.w, in.local_px.y > 0.0);
    var r = select(r_left, r_right, in.local_px.x > 0.0);
    r = min(r, min(in.half_size.x, in.half_size.y));
    let q = abs(in.local_px) - in.half_size + vec2<f32>(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - r;
}

fn tessera_sdf_alpha(in: ShaderInput) -> f32 {
    return clamp(0.5 - tessera_sdf_dist(in), 0.0, 1.0);
}
"#;

/// Per-instance GPU data for anti-aliased SDF line segments.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct LineInstance {
    pub p0: [f32; 2],
    pub p1: [f32; 2],
    pub color: [f32; 4],
    pub clip_rect: [f32; 4],
    pub width: f32,
    pub _pad: [f32; 3],
}

pub(crate) const SDF_LINE_WGSL: &str = r#"
struct Globals {
    viewport_size: vec2<f32>,
    time: f32,
    scale_factor: f32,
    cursor_pos: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> globals: Globals;

struct LineInput {
    @location(0) p0: vec2<f32>,
    @location(1) p1: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) clip_rect: vec4<f32>,
    @location(4) width: f32,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) pixel_pos: vec2<f32>,
    @location(1) p0: vec2<f32>,
    @location(2) p1: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) clip_rect: vec4<f32>,
    @location(5) half_width: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, inst: LineInput) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let unit = corners[vid];
    let hw = max(inst.width * 0.5, 0.5);
    let pad = hw + 2.0;

    let min_p = min(inst.p0, inst.p1) - vec2<f32>(pad);
    let max_p = max(inst.p0, inst.p1) + vec2<f32>(pad);
    let pixel_pos = mix(min_p, max_p, unit);

    let ndc = vec2<f32>(
        (pixel_pos.x / globals.viewport_size.x) * 2.0 - 1.0,
        1.0 - (pixel_pos.y / globals.viewport_size.y) * 2.0,
    );

    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.pixel_pos = pixel_pos;
    out.p0 = inst.p0;
    out.p1 = inst.p1;
    out.color = inst.color;
    out.clip_rect = inst.clip_rect;
    out.half_width = hw;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if (in.clip_rect.z >= 0.0) {
        let p = in.clip_pos.xy;
        if (in.clip_rect.z <= 0.0 || in.clip_rect.w <= 0.0
            || p.x < in.clip_rect.x
            || p.y < in.clip_rect.y
            || p.x > in.clip_rect.x + in.clip_rect.z
            || p.y > in.clip_rect.y + in.clip_rect.w) {
            discard;
        }
    }
    let pa = in.pixel_pos - in.p0;
    let ba = in.p1 - in.p0;
    let denom = max(dot(ba, ba), 0.0001);
    let h = clamp(dot(pa, ba) / denom, 0.0, 1.0);
    let dist = length(pa - ba * h) - in.half_width;
    let alpha = clamp(0.5 - dist, 0.0, 1.0) * in.color.a;
    if (alpha <= 0.001) {
        discard;
    }
    return vec4<f32>(in.color.rgb, alpha);
}
"#;

/// Per-instance GPU data for textured quads (RGBA textures & single-channel R8 font atlas).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct TexturedInstance {
    pub bounds: [f32; 4],
    pub uv_rect: [f32; 4], // [u0, v0, u1, v1]
    pub tint: [f32; 4],
    pub clip_rect: [f32; 4],
    /// `[radius, is_r8_mask, 0.0, 0.0]`
    pub extra: [f32; 4],
}

pub(crate) const TEXTURED_QUAD_WGSL: &str = r#"
struct Globals {
    viewport_size: vec2<f32>,
    time: f32,
    scale_factor: f32,
    cursor_pos: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> globals: Globals;

@group(1) @binding(0)
var tex: texture_2d<f32>;

@group(1) @binding(1)
var tex_sampler: sampler;

struct TexInput {
    @location(0) bounds: vec4<f32>,
    @location(1) uv_rect: vec4<f32>,
    @location(2) tint: vec4<f32>,
    @location(3) clip_rect: vec4<f32>,
    @location(4) extra: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) pixel_pos: vec2<f32>,
    @location(1) local_pos: vec2<f32>,
    @location(2) half_size: vec2<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) tint: vec4<f32>,
    @location(5) clip_rect: vec4<f32>,
    @location(6) extra: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, inst: TexInput) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let unit = corners[vid];
    let origin = inst.bounds.xy;
    let size = inst.bounds.zw;
    let half_size = size * 0.5;
    let pixel_pos = origin + unit * size;

    let ndc = vec2<f32>(
        (pixel_pos.x / globals.viewport_size.x) * 2.0 - 1.0,
        1.0 - (pixel_pos.y / globals.viewport_size.y) * 2.0,
    );

    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.pixel_pos = pixel_pos;
    out.local_pos = pixel_pos - (origin + half_size);
    out.half_size = half_size;
    out.uv = mix(inst.uv_rect.xy, inst.uv_rect.zw, unit);
    out.tint = inst.tint;
    out.clip_rect = inst.clip_rect;
    out.extra = inst.extra;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Sample with explicit LOD 0.0 before any branch/discard (safe across DX12/Vulkan/GL).
    let raw = textureSampleLevel(tex, tex_sampler, in.uv, 0.0);
    let sample_col = select(raw, vec4<f32>(1.0, 1.0, 1.0, raw.r), in.extra.y > 0.5);

    if (in.clip_rect.z >= 0.0) {
        let p = in.clip_pos.xy;
        if (in.clip_rect.z <= 0.0 || in.clip_rect.w <= 0.0
            || p.x < in.clip_rect.x
            || p.y < in.clip_rect.y
            || p.x > in.clip_rect.x + in.clip_rect.z
            || p.y > in.clip_rect.y + in.clip_rect.w) {
            discard;
        }
    }

    let radius = in.extra.x;
    var mask = 1.0;
    if (radius > 0.0) {
        let r = min(radius, min(in.half_size.x, in.half_size.y));
        let q = abs(in.local_pos) - in.half_size + vec2<f32>(r);
        let dist = min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - r;
        mask = clamp(0.5 - dist, 0.0, 1.0);
        if (mask <= 0.001) {
            discard;
        }
    }

    let col = sample_col * in.tint;
    let a = col.a * mask;
    if (a <= 0.001) {
        discard;
    }
    return vec4<f32>(col.rgb, a);
}
"#;

/// Uniforms for the GPU circular radial reveal transition (View Transitions API equivalent).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct RadialTransitionUniforms {
    pub origin_px: [f32; 2],
    pub radius_px: f32,
    pub feather_px: f32,
    pub surf_size: [f32; 2],
    pub _pad: [f32; 2],
}

/// Fullscreen triangle shader that reveals the live frame inside a growing circle
/// while keeping the frozen previous frame snapshot outside the circle.
pub(crate) const RADIAL_TRANSITION_WGSL: &str = r#"
struct RadialUniforms {
    origin_px: vec2<f32>,
    radius_px: f32,
    feather_px: f32,
    surf_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var old_tex: texture_2d<f32>;

@group(0) @binding(1)
var old_sampler: sampler;

@group(0) @binding(2)
var<uniform> u: RadialUniforms;

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VertexOutput {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = pos[vid];
    var out: VertexOutput;
    out.clip_pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let old_col = textureSampleLevel(old_tex, old_sampler, in.uv, 0.0);
    let d = distance(in.clip_pos.xy, u.origin_px);
    let f = max(u.feather_px, 0.5);
    let mask = smoothstep(u.radius_px - f, u.radius_px + f, d);
    if (mask <= 0.001) {
        discard;
    }
    return vec4<f32>(old_col.rgb, old_col.a * mask);
}
"#;
