//! GPU-accelerated 2D SDF, crisp vector line, dynamic texture, text, and custom WGSL shader renderer.

pub mod painter;
pub mod png;
pub mod renderer;
pub mod shader;
pub mod text;

pub use painter::{DrawList, Painter, QuadBuilder, TextureId};
pub use png::{encode_png_rgba, write_png_rgba};
pub use renderer::{
    RenderError, Renderer, RendererConfig, SecondarySurface, VulkanDeviceId, VulkanExternalHandle,
};
pub use shader::{ShaderId, ShaderParams, CUSTOM_SHADER_PRELUDE};
pub use tessera_core::{GpuBackend, PresentMode};
pub use text::{FontAtlas, FontKind, PositionedGlyph, TextCacheStats};
pub use wgpu;
