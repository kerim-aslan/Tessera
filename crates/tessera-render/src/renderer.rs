//! `wgpu` surface, pipeline manager, quad/line/texture/text batching, and custom WGSL shader execution.

use std::path::Path;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::painter::{DrawCommand, DrawList, TextureId, FONT_ATLAS_TEXTURE_ID};
use crate::png::write_png_rgba;
use crate::shader::{
    CustomShaderUniforms, LineInstance, QuadGlobals, QuadInstance, RadialTransitionUniforms,
    ShaderId, TexturedInstance, CUSTOM_SHADER_PRELUDE, RADIAL_TRANSITION_WGSL, SDF_LINE_WGSL,
    SDF_QUAD_WGSL, TEXTURED_QUAD_WGSL,
};
use tessera_core::{GpuAdapterMatch, GpuBackend, Point, PresentMode};
use crate::text::{FontAtlas, ATLAS_SIZE};

/// Hardware identifier for a Vulkan physical device, used to guarantee matching GPU
/// selection on dual-GPU laptops (Intel + NVIDIA) and external memory import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VulkanDeviceId {
    pub device_uuid: [u8; 16],
    pub device_luid: Option<[u8; 8]>,
    pub vendor_id: u32,
    pub device_id: u32,
}

/// Configuration for initializing a windowed `Renderer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RendererConfig {
    pub transparent: bool,
    pub backend: GpuBackend,
    pub present_mode: PresentMode,
    pub adapter_match: GpuAdapterMatch,
}

#[derive(Debug)]
pub enum RenderError {
    SurfaceCreation(String),
    NoAdapter,
    DeviceRequest(String),
    ShaderCompile(String),
    OffscreenReadback(String),
    ExternalMemory(String),
    Io(String),
}

/// Platform external memory handle for zero-copy Vulkan texture import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VulkanExternalHandle {
    /// Windows NT `HANDLE` (`VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT`).
    Win32Handle(usize),
    /// Unix/Linux POSIX file descriptor (`VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_FD_BIT`).
    OpaqueFd(i32),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SurfaceCreation(e) => write!(f, "Failed to create wgpu surface: {e}"),
            Self::NoAdapter => write!(f, "No compatible GPU adapter found"),
            Self::DeviceRequest(e) => write!(f, "Failed to request GPU device: {e}"),
            Self::ShaderCompile(e) => write!(f, "Shader error: {e}"),
            Self::OffscreenReadback(e) => write!(f, "Offscreen readback error: {e}"),
            Self::ExternalMemory(e) => write!(f, "External memory import error: {e}"),
            Self::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for RenderError {}

const INITIAL_QUAD_CAPACITY: usize = 2048;
const INITIAL_LINE_CAPACITY: usize = 1024;
const INITIAL_TEX_CAPACITY: usize = 4096;
const INITIAL_CUSTOM_DRAWS: usize = 64;

struct GpuTexture {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    width: u32,
    height: u32,
    nearest: bool,
    format: wgpu::TextureFormat,
}

enum Batch {
    Quads {
        start: u32,
        count: u32,
    },
    Lines {
        start: u32,
        count: u32,
    },
    Textured {
        texture_id: TextureId,
        start: u32,
        count: u32,
    },
    Custom {
        shader_id: ShaderId,
        uniform_idx: u32,
        clip_rect: [f32; 4],
    },
}

/// Secondary OS window swapchain surface sharing the primary `Renderer`'s GPU device,
/// pipelines, font atlas, and textures (including zero-copy Vulkan external textures).
pub struct SecondarySurface {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    supported_alpha_modes: Vec<wgpu::CompositeAlphaMode>,
    pub width: u32,
    pub height: u32,
}

impl SecondarySurface {
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

enum RenderTarget {
    Surface {
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
        supported_alpha_modes: Vec<wgpu::CompositeAlphaMode>,
        supported_present_modes: Vec<wgpu::PresentMode>,
    },
    Offscreen {
        texture: wgpu::Texture,
        view: wgpu::TextureView,
        width: u32,
        height: u32,
    },
}

struct RadialTransitionState {
    active: bool,
    origin_logical: Point,
    elapsed: f32,
    duration: f32,
    tex: Option<wgpu::Texture>,
    view: Option<wgpu::TextureView>,
    bind_group: Option<wgpu::BindGroup>,
    tex_size: (u32, u32),
}

impl RadialTransitionState {
    fn new() -> Self {
        Self {
            active: false,
            origin_logical: Point::ZERO,
            elapsed: 0.0,
            duration: 0.42,
            tex: None,
            view: None,
            bind_group: None,
            tex_size: (0, 0),
        }
    }
}

pub struct Renderer {
    instance: wgpu::Instance,
    target: RenderTarget,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    vulkan_external_memory_enabled: bool,
    vulkan_device_id: Option<VulkanDeviceId>,

    // Shared globals uniform
    quad_globals_buf: wgpu::Buffer,
    quad_globals_bg: wgpu::BindGroup,

    // Built-in SDF quad pipeline
    quad_pipeline: wgpu::RenderPipeline,
    quad_instance_buf: wgpu::Buffer,
    quad_instance_capacity: usize,

    // Built-in SDF line pipeline
    line_pipeline: wgpu::RenderPipeline,
    line_instance_buf: wgpu::Buffer,
    line_instance_capacity: usize,

    // Built-in textured quad pipeline (RGBA textures + R8 glyph atlas)
    tex_pipeline: wgpu::RenderPipeline,
    tex_bgl: wgpu::BindGroupLayout,
    sampler_nearest: wgpu::Sampler,
    sampler_linear: wgpu::Sampler,
    tex_instance_buf: wgpu::Buffer,
    tex_instance_capacity: usize,
    textures: Vec<Option<GpuTexture>>,
    free_textures: Vec<usize>,

    // Built-in font atlas (also implements `TextMeasurer`)
    pub fonts: FontAtlas,

    // Custom WGSL shader infrastructure
    custom_bgl: wgpu::BindGroupLayout,
    custom_uniform_buf: wgpu::Buffer,
    custom_uniform_bg: wgpu::BindGroup,
    custom_uniform_capacity: usize,
    custom_pipelines: Vec<wgpu::RenderPipeline>,

    // GPU circular radial reveal transition (View Transitions API equivalent)
    radial_bgl: wgpu::BindGroupLayout,
    radial_pipeline: wgpu::RenderPipeline,
    radial_uniform_buf: wgpu::Buffer,
    radial: RadialTransitionState,

    // Reusable per-frame staging vectors (zero heap allocations in steady state)
    frame_quads: Vec<QuadInstance>,
    frame_lines: Vec<LineInstance>,
    frame_tex_insts: Vec<TexturedInstance>,
    frame_custom_uniforms: Vec<CustomShaderUniforms>,
    frame_batches: Vec<Batch>,
}

fn create_fast_instance(transparent: bool, backend: GpuBackend) -> wgpu::Instance {
    // Explicit `WindowConfig` / `RendererConfig` backend takes priority over env var and default.
    let backends = match backend {
        GpuBackend::Vulkan => wgpu::Backends::VULKAN,
        GpuBackend::Dx12 => wgpu::Backends::DX12,
        GpuBackend::Gl => wgpu::Backends::GL,
        GpuBackend::Primary => wgpu::Backends::PRIMARY,
        GpuBackend::Auto => {
            // Allow explicit backend override via `TESSERA_BACKEND=gl|dx12|vk|primary`.
            match std::env::var("TESSERA_BACKEND").as_deref() {
                Ok("gl") | Ok("opengl") => wgpu::Backends::GL,
                Ok("dx12") => wgpu::Backends::DX12,
                Ok("vk") | Ok("vulkan") => wgpu::Backends::VULKAN,
                Ok("primary") => wgpu::Backends::PRIMARY,
                _ => {
                    #[cfg(windows)]
                    {
                        // On Windows opaque windows (the common case), native WGL (`Backends::GL`)
                        // attaches directly to the active desktop GPU in ~90ms without enumerating
                        // DXGI adapters or waking a sleeping Optimus/hybrid discrete GPU (~2,000ms
                        // hardware stall in DX12). Transparent Mica/Acrylic/frameless-alpha windows
                        // keep DX12 for DWM DirectComposition `PreMultiplied` alpha.
                        if transparent {
                            wgpu::Backends::DX12
                        } else {
                            wgpu::Backends::GL
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        let _ = transparent;
                        wgpu::Backends::PRIMARY
                    }
                }
            }
        }
    };

    // Disable heavy D3D12/Vulkan/GL debug validation layers by default (even in `cargo run`
    // debug builds, where `d3d12SDKLayers.dll` adds 500–2500ms to device & pipeline startup).
    // Opt in anytime via `TESSERA_GPU_DEBUG=1`.
    let flags = if std::env::var_os("TESSERA_GPU_DEBUG").is_some() {
        wgpu::InstanceFlags::from_build_config()
    } else {
        wgpu::InstanceFlags::empty()
    };

    wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends,
        flags,
        ..Default::default()
    })
}

fn preferred_power_preference() -> wgpu::PowerPreference {
    // Desktop 2D UI runs smoothly at 120+ FPS on integrated GPUs without keeping laptop
    // discrete GPUs awake. Opt into discrete GPU via `TESSERA_GPU=high`.
    if matches!(
        std::env::var("TESSERA_GPU").as_deref(),
        Ok("high") | Ok("discrete")
    ) {
        wgpu::PowerPreference::HighPerformance
    } else {
        wgpu::PowerPreference::LowPower
    }
}

fn parse_hex_bytes<const N: usize>(hex: &str) -> Option<[u8; N]> {
    let cleaned = hex.trim().replace(['-', ':'], "");
    if cleaned.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&cleaned[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn effective_adapter_match(requested: GpuAdapterMatch) -> GpuAdapterMatch {
    if requested != GpuAdapterMatch::Auto {
        return requested;
    }
    if let Ok(raw) = std::env::var("TESSERA_GPU_LUID") {
        if let Some(luid) = parse_hex_bytes::<8>(&raw) {
            return GpuAdapterMatch::Luid(luid);
        }
    }
    if let Ok(raw) = std::env::var("TESSERA_GPU_UUID") {
        if let Some(uuid) = parse_hex_bytes::<16>(&raw) {
            return GpuAdapterMatch::Uuid(uuid);
        }
    }
    GpuAdapterMatch::Auto
}

fn query_vulkan_device_id(adapter: &wgpu::Adapter) -> Option<VulkanDeviceId> {
    use ash::vk;

    let info = adapter.get_info();
    unsafe {
        adapter.as_hal::<wgpu::hal::api::Vulkan, _, _>(|hal_adapter| {
            let hal_adapter = hal_adapter?;
            let raw_inst = hal_adapter.shared_instance().raw_instance();
            let phys_dev = hal_adapter.raw_physical_device();
            let props = raw_inst.get_physical_device_properties(phys_dev);
            if props.api_version < vk::API_VERSION_1_1 {
                return None;
            }
            let mut id_props = vk::PhysicalDeviceIDProperties::default();
            let mut props2 = vk::PhysicalDeviceProperties2::default().push_next(&mut id_props);
            raw_inst.get_physical_device_properties2(phys_dev, &mut props2);
            let device_luid = if id_props.device_luid_valid == vk::TRUE {
                Some(id_props.device_luid)
            } else {
                None
            };
            Some(VulkanDeviceId {
                device_uuid: id_props.device_uuid,
                device_luid,
                vendor_id: info.vendor,
                device_id: info.device,
            })
        })
    }
}

fn select_matching_adapter(
    instance: &wgpu::Instance,
    backends: wgpu::Backends,
    adapter_match: GpuAdapterMatch,
    surface: Option<&wgpu::Surface<'_>>,
) -> Option<wgpu::Adapter> {
    let candidates = instance.enumerate_adapters(backends);
    for adapter in candidates {
        if let Some(surf) = surface {
            if !adapter.is_surface_supported(surf) {
                continue;
            }
        }
        let Some(id) = query_vulkan_device_id(&adapter) else {
            continue;
        };
        let matched = match adapter_match {
            GpuAdapterMatch::Auto => false,
            GpuAdapterMatch::Luid(luid) => id.device_luid == Some(luid),
            GpuAdapterMatch::Uuid(uuid) => id.device_uuid == uuid,
        };
        if matched {
            return Some(adapter);
        }
    }
    None
}

fn request_device_with_external_memory(
    adapter: &wgpu::Adapter,
    desc: &wgpu::DeviceDescriptor<'_>,
) -> Result<(wgpu::Device, wgpu::Queue, bool), RenderError> {
    use ash::vk;

    // Attempt to open a Vulkan logical device with external memory extensions enabled.
    let vk_attempt: Option<Result<(wgpu::Device, wgpu::Queue, bool), RenderError>> = unsafe {
        adapter.as_hal::<wgpu::hal::api::Vulkan, _, _>(|hal_adapter| {
            let hal_adapter = hal_adapter?;
            let caps = hal_adapter.physical_device_capabilities();

            #[cfg(windows)]
            let platform_ext = ash::khr::external_memory_win32::NAME;
            #[cfg(unix)]
            let platform_ext = ash::khr::external_memory_fd::NAME;
            #[cfg(not(any(windows, unix)))]
            return None;

            if !caps.supports_extension(platform_ext) {
                return None;
            }

            let mut enabled_exts = hal_adapter.required_device_extensions(desc.required_features);
            for ext in [
                ash::khr::external_memory::NAME,
                ash::khr::get_memory_requirements2::NAME,
                ash::khr::dedicated_allocation::NAME,
                platform_ext,
            ] {
                if caps.supports_extension(ext) && !enabled_exts.contains(&ext) {
                    enabled_exts.push(ext);
                }
            }

            let mut enabled_phd_features =
                hal_adapter.physical_device_features(&enabled_exts, desc.required_features);

            let family_index = 0u32;
            let priorities = [1.0f32];
            let family_info = vk::DeviceQueueCreateInfo::default()
                .queue_family_index(family_index)
                .queue_priorities(&priorities);
            let family_infos = [family_info];
            let ext_ptrs: Vec<*const std::ffi::c_char> =
                enabled_exts.iter().map(|s| s.as_ptr()).collect();

            let pre_info = vk::DeviceCreateInfo::default()
                .queue_create_infos(&family_infos)
                .enabled_extension_names(&ext_ptrs);
            let create_info = enabled_phd_features.add_to_device_create(pre_info);

            let raw_inst = hal_adapter.shared_instance().raw_instance();
            let phys_dev = hal_adapter.raw_physical_device();
            let raw_device = match raw_inst.create_device(phys_dev, &create_info, None) {
                Ok(d) => d,
                Err(_) => return None,
            };

            let open_dev = match hal_adapter.device_from_raw(
                raw_device.clone(),
                None,
                &enabled_exts,
                desc.required_features,
                &desc.memory_hints,
                family_index,
                0,
            ) {
                Ok(d) => d,
                Err(_) => {
                    raw_device.destroy_device(None);
                    return None;
                }
            };

            match adapter.create_device_from_hal::<wgpu::hal::api::Vulkan>(open_dev, desc, None) {
                Ok((device, queue)) => Some(Ok((device, queue, true))),
                Err(e) => Some(Err(RenderError::DeviceRequest(e.to_string()))),
            }
        })
    };

    if let Some(Ok(res)) = vk_attempt {
        return Ok(res);
    }

    let (device, queue) = pollster::block_on(adapter.request_device(desc, None))
        .map_err(|e| RenderError::DeviceRequest(e.to_string()))?;
    Ok((device, queue, false))
}

fn profiling_enabled() -> bool {
    std::env::var_os("TESSERA_PROFILE").is_some()
}

impl Renderer {
    pub fn new(window: Arc<Window>, transparent: bool) -> Result<Self, RenderError> {
        Self::new_with_config(
            window,
            RendererConfig {
                transparent,
                ..Default::default()
            },
            None,
        )
    }

    /// Initializes the GPU renderer, optionally reusing a `FontAtlas` already loading on a
    /// background thread (started before window creation) to overlap font & GPU init.
    pub fn new_with_font_handle(
        window: Arc<Window>,
        transparent: bool,
        font_handle: Option<std::thread::JoinHandle<FontAtlas>>,
    ) -> Result<Self, RenderError> {
        Self::new_with_config(
            window,
            RendererConfig {
                transparent,
                ..Default::default()
            },
            font_handle,
        )
    }

    /// Initializes the GPU renderer with explicit transparency, backend, and present mode settings.
    pub fn new_with_config(
        window: Arc<Window>,
        renderer_config: RendererConfig,
        font_handle: Option<std::thread::JoinHandle<FontAtlas>>,
    ) -> Result<Self, RenderError> {
        let transparent = renderer_config.transparent;
        let prof = profiling_enabled();
        let t0 = std::time::Instant::now();
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        // Kick off parallel font parsing immediately if caller did not pre-spawn it.
        let font_handle = font_handle.unwrap_or_else(|| std::thread::spawn(FontAtlas::new));
        let power_preference = preferred_power_preference();

        let adapter_match = effective_adapter_match(renderer_config.adapter_match);
        let mut instance = create_fast_instance(transparent, renderer_config.backend);
        let t_inst = t0.elapsed();
        let mut surface = instance
            .create_surface(window.clone())
            .map_err(|e| RenderError::SurfaceCreation(e.to_string()))?;
        let t_surf = t0.elapsed();

        let adapter = if adapter_match != GpuAdapterMatch::Auto {
            let match_backends = if renderer_config.backend == GpuBackend::Auto {
                wgpu::Backends::VULKAN
            } else {
                wgpu::Backends::all()
            };
            select_matching_adapter(&instance, match_backends, adapter_match, Some(&surface))
                .ok_or(RenderError::NoAdapter)?
        } else {
            match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })) {
                Some(a) => a,
                None => {
                    // Fallback to DX12 / all primary backends if the fast backend is unavailable.
                    let fallback_backends = if cfg!(windows) {
                        wgpu::Backends::DX12 | wgpu::Backends::PRIMARY
                    } else {
                        wgpu::Backends::PRIMARY
                    };
                    instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                        backends: fallback_backends,
                        flags: wgpu::InstanceFlags::empty(),
                        ..Default::default()
                    });
                    surface = instance
                        .create_surface(window)
                        .map_err(|e| RenderError::SurfaceCreation(e.to_string()))?;
                    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference,
                        compatible_surface: Some(&surface),
                        force_fallback_adapter: false,
                    }))
                    .ok_or(RenderError::NoAdapter)?
                }
            }
        };
        let t_adp = t0.elapsed();
        let adapter_name = if prof { adapter.get_info().name } else { String::new() };
        let vulkan_device_id = query_vulkan_device_id(&adapter);

        let device_desc = wgpu::DeviceDescriptor {
            label: Some("tessera-device"),
            required_features: wgpu::Features::empty(),
            required_limits: adapter.limits(),
            memory_hints: wgpu::MemoryHints::Performance,
        };
        let (device, queue, vulkan_external_memory_enabled) =
            request_device_with_external_memory(&adapter, &device_desc)?;
        let t_dev = t0.elapsed();

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let alpha_mode = pick_alpha_mode(&caps.alpha_modes, transparent);
        let present_mode = pick_present_mode(&caps.present_modes, renderer_config.present_mode);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let t_cfg = t0.elapsed();

        let target = RenderTarget::Surface {
            surface,
            config,
            supported_alpha_modes: caps.alpha_modes,
            supported_present_modes: caps.present_modes,
        };
        let fonts = font_handle.join().unwrap_or_else(|_| FontAtlas::new());
        let t_fnt = t0.elapsed();
        let out = Self::from_target(
            instance,
            target,
            adapter,
            device,
            queue,
            format,
            width,
            height,
            fonts,
            vulkan_external_memory_enabled,
            vulkan_device_id,
        );
        let t_pipe = t0.elapsed();
        if prof {
            eprintln!(
                "[tessera-prof] gpu='{}' inst={:.0}ms surf={:.0}ms adp={:.0}ms dev={:.0}ms cfg={:.0}ms font_wait={:.0}ms pipe={:.0}ms total={:.0}ms",
                adapter_name,
                t_inst.as_secs_f64() * 1000.0,
                (t_surf - t_inst).as_secs_f64() * 1000.0,
                (t_adp - t_surf).as_secs_f64() * 1000.0,
                (t_dev - t_adp).as_secs_f64() * 1000.0,
                (t_cfg - t_dev).as_secs_f64() * 1000.0,
                (t_fnt - t_cfg).as_secs_f64() * 1000.0,
                (t_pipe - t_fnt).as_secs_f64() * 1000.0,
                t_pipe.as_secs_f64() * 1000.0,
            );
        }
        Ok(out)
    }

    /// Creates a silent, windowless offscreen GPU renderer for headless PNG snapshots and visual CI.
    pub fn new_headless(width: u32, height: u32) -> Result<Self, RenderError> {
        let prof = profiling_enabled();
        let t0 = std::time::Instant::now();
        let width = width.max(1);
        let height = height.max(1);
        let font_handle = std::thread::spawn(FontAtlas::new);
        let power_preference = preferred_power_preference();
        let mut instance = create_fast_instance(false, GpuBackend::Auto);
        let t_inst = t0.elapsed();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .or_else(|| {
            let fallback = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends: wgpu::Backends::DX12 | wgpu::Backends::PRIMARY,
                flags: wgpu::InstanceFlags::empty(),
                ..Default::default()
            });
            let found = pollster::block_on(fallback.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference,
                compatible_surface: None,
                force_fallback_adapter: false,
            }))
            .or_else(|| {
                pollster::block_on(fallback.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference,
                    compatible_surface: None,
                    force_fallback_adapter: true,
                }))
            });
            if found.is_some() {
                instance = fallback;
            }
            found
        })
        .ok_or(RenderError::NoAdapter)?;
        let t_adp = t0.elapsed();
        let adapter_name = if prof { adapter.get_info().name } else { String::new() };
        let vulkan_device_id = query_vulkan_device_id(&adapter);

        let device_desc = wgpu::DeviceDescriptor {
            label: Some("tessera-headless-device"),
            required_features: wgpu::Features::empty(),
            required_limits: adapter.limits(),
            memory_hints: wgpu::MemoryHints::Performance,
        };
        let (device, queue, vulkan_external_memory_enabled) =
            request_device_with_external_memory(&adapter, &device_desc)?;
        let t_dev = t0.elapsed();

        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let (texture, view) = create_offscreen_target(&device, width, height, format);
        let target = RenderTarget::Offscreen {
            texture,
            view,
            width,
            height,
        };
        let fonts = font_handle.join().unwrap_or_else(|_| FontAtlas::new());
        let t_fnt = t0.elapsed();
        let out = Self::from_target(
            instance,
            target,
            adapter,
            device,
            queue,
            format,
            width,
            height,
            fonts,
            vulkan_external_memory_enabled,
            vulkan_device_id,
        );
        let t_pipe = t0.elapsed();
        if prof {
            eprintln!(
                "[tessera-prof] gpu='{}' inst={:.0}ms adp={:.0}ms dev={:.0}ms font_wait={:.0}ms pipe={:.0}ms total={:.0}ms",
                adapter_name,
                t_inst.as_secs_f64() * 1000.0,
                (t_adp - t_inst).as_secs_f64() * 1000.0,
                (t_dev - t_adp).as_secs_f64() * 1000.0,
                (t_fnt - t_dev).as_secs_f64() * 1000.0,
                (t_pipe - t_fnt).as_secs_f64() * 1000.0,
                t_pipe.as_secs_f64() * 1000.0,
            );
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn from_target(
        instance: wgpu::Instance,
        target: RenderTarget,
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        fonts: FontAtlas,
        vulkan_external_memory_enabled: bool,
        vulkan_device_id: Option<VulkanDeviceId>,
    ) -> Self {

        // Shared globals
        let quad_globals = QuadGlobals {
            viewport_size: [width as f32, height as f32],
            time: 0.0,
            scale_factor: 1.0,
            cursor_pos: [-10000.0, -10000.0],
            _pad: [0.0, 0.0],
        };
        let quad_globals_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("tessera-quad-globals"),
            contents: bytemuck::bytes_of(&quad_globals),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let quad_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tessera-quad-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let quad_globals_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tessera-quad-globals-bg"),
            layout: &quad_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: quad_globals_buf.as_entire_binding(),
            }],
        });

        let quad_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tessera-quad-pipeline-layout"),
            bind_group_layouts: &[&quad_bgl],
            push_constant_ranges: &[],
        });

        let tex_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tessera-tex-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let tex_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tessera-tex-pipeline-layout"),
            bind_group_layouts: &[&quad_bgl, &tex_bgl],
            push_constant_ranges: &[],
        });

        // Built-in SDF Quad Pipeline
        let quad_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tessera-sdf-quad-shader"),
            source: wgpu::ShaderSource::Wgsl(SDF_QUAD_WGSL.into()),
        });
        let quad_instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<QuadInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 16, shader_location: 1, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 32, shader_location: 2, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 48, shader_location: 3, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 64, shader_location: 4, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 80, shader_location: 5, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 96, shader_location: 6, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 112, shader_location: 7, format: wgpu::VertexFormat::Float32x4 },
            ],
        };
        let quad_pipeline = create_alpha_pipeline(
            &device,
            "tessera-sdf-quad-pipeline",
            &quad_layout,
            &quad_shader,
            &[quad_instance_layout],
            format,
        );

        // Built-in SDF Line Pipeline
        let line_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tessera-sdf-line-shader"),
            source: wgpu::ShaderSource::Wgsl(SDF_LINE_WGSL.into()),
        });
        let line_instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<LineInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x2 },
                wgpu::VertexAttribute { offset: 8, shader_location: 1, format: wgpu::VertexFormat::Float32x2 },
                wgpu::VertexAttribute { offset: 16, shader_location: 2, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 32, shader_location: 3, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 48, shader_location: 4, format: wgpu::VertexFormat::Float32 },
            ],
        };
        let line_pipeline = create_alpha_pipeline(
            &device,
            "tessera-sdf-line-pipeline",
            &quad_layout,
            &line_shader,
            &[line_instance_layout],
            format,
        );

        // Built-in Textured Quad Pipeline
        let tex_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tessera-textured-quad-shader"),
            source: wgpu::ShaderSource::Wgsl(TEXTURED_QUAD_WGSL.into()),
        });
        let tex_instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<TexturedInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 16, shader_location: 1, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 32, shader_location: 2, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 48, shader_location: 3, format: wgpu::VertexFormat::Float32x4 },
                wgpu::VertexAttribute { offset: 64, shader_location: 4, format: wgpu::VertexFormat::Float32x4 },
            ],
        };
        let tex_pipeline = create_alpha_pipeline(
            &device,
            "tessera-textured-quad-pipeline",
            &tex_layout,
            &tex_shader,
            &[tex_instance_layout],
            format,
        );

        let quad_instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tessera-quad-instances"),
            size: (INITIAL_QUAD_CAPACITY * std::mem::size_of::<QuadInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let line_instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tessera-line-instances"),
            size: (INITIAL_LINE_CAPACITY * std::mem::size_of::<LineInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler_nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("tessera-sampler-nearest"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let sampler_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("tessera-sampler-linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let tex_instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tessera-tex-instances"),
            size: (INITIAL_TEX_CAPACITY * std::mem::size_of::<TexturedInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Slot 0: Single-channel R8Unorm Font Atlas texture
        let font_tex = create_gpu_texture(
            &device,
            &tex_bgl,
            &sampler_linear,
            ATLAS_SIZE,
            ATLAS_SIZE,
            false,
            wgpu::TextureFormat::R8Unorm,
        );
        let textures = vec![Some(font_tex)];

        // Custom WGSL Shader Infrastructure
        let custom_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tessera-custom-shader-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(
                        std::mem::size_of::<CustomShaderUniforms>() as u64,
                    ),
                },
                count: None,
            }],
        });
        let (custom_uniform_buf, custom_uniform_bg) =
            create_custom_uniform_buffer(&device, &custom_bgl, INITIAL_CUSTOM_DRAWS);

        // GPU radial reveal transition pipeline
        let radial_uniform_init = RadialTransitionUniforms {
            origin_px: [0.0, 0.0],
            radius_px: 0.0,
            feather_px: 1.5,
            surf_size: [width as f32, height as f32],
            _pad: [0.0, 0.0],
        };
        let radial_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("tessera-radial-uniforms"),
            contents: bytemuck::bytes_of(&radial_uniform_init),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let radial_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tessera-radial-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let radial_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tessera-radial-transition-shader"),
            source: wgpu::ShaderSource::Wgsl(RADIAL_TRANSITION_WGSL.into()),
        });
        let radial_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tessera-radial-pipeline-layout"),
            bind_group_layouts: &[&radial_bgl],
            push_constant_ranges: &[],
        });
        let radial_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tessera-radial-pipeline"),
            layout: Some(&radial_layout),
            vertex: wgpu::VertexState {
                module: &radial_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &radial_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        Self {
            instance,
            target,
            adapter,
            device,
            queue,
            format,
            vulkan_external_memory_enabled,
            vulkan_device_id,
            quad_globals_buf,
            quad_globals_bg,
            quad_pipeline,
            quad_instance_buf,
            quad_instance_capacity: INITIAL_QUAD_CAPACITY,
            line_pipeline,
            line_instance_buf,
            line_instance_capacity: INITIAL_LINE_CAPACITY,
            tex_pipeline,
            tex_bgl,
            sampler_nearest,
            sampler_linear,
            tex_instance_buf,
            tex_instance_capacity: INITIAL_TEX_CAPACITY,
            textures,
            free_textures: Vec::new(),
            fonts,
            custom_bgl,
            custom_uniform_buf,
            custom_uniform_bg,
            custom_uniform_capacity: INITIAL_CUSTOM_DRAWS,
            custom_pipelines: Vec::new(),
            radial_bgl,
            radial_pipeline,
            radial_uniform_buf,
            radial: RadialTransitionState::new(),
            frame_quads: Vec::with_capacity(512),
            frame_lines: Vec::with_capacity(128),
            frame_tex_insts: Vec::with_capacity(1024),
            frame_custom_uniforms: Vec::with_capacity(16),
            frame_batches: Vec::with_capacity(64),
        }
    }

    /// Reconfigures the swapchain alpha compositing mode at runtime (e.g. toggling Mica/Acrylic).
    pub fn set_transparent(&mut self, transparent: bool) {
        if let RenderTarget::Surface {
            surface,
            config,
            supported_alpha_modes,
            ..
        } = &mut self.target
        {
            let next = pick_alpha_mode(supported_alpha_modes, transparent);
            if config.alpha_mode != next {
                config.alpha_mode = next;
                if config.width > 0 && config.height > 0 {
                    surface.configure(&self.device, config);
                }
            }
        }
    }

    /// Returns a reference to the underlying `wgpu::Device` (for zero-copy interop/import).
    pub fn wgpu_device(&self) -> &wgpu::Device {
        &self.device
    }

    /// Returns a reference to the underlying `wgpu::Queue`.
    pub fn wgpu_queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Returns a reference to the selected `wgpu::Adapter`.
    pub fn wgpu_adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    /// Returns the active surface / offscreen target texture format.
    pub fn surface_format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Returns the active swapchain `PresentMode`, or `None` for headless offscreen renderers.
    pub fn present_mode(&self) -> Option<wgpu::PresentMode> {
        match &self.target {
            RenderTarget::Surface { config, .. } => Some(config.present_mode),
            RenderTarget::Offscreen { .. } => None,
        }
    }

    /// Reconfigures the swapchain presentation mode at runtime (falling back if unsupported).
    pub fn set_present_mode(&mut self, present_mode: PresentMode) {
        if let RenderTarget::Surface {
            surface,
            config,
            supported_present_modes,
            ..
        } = &mut self.target
        {
            let next = pick_present_mode(supported_present_modes, present_mode);
            if config.present_mode != next {
                config.present_mode = next;
                if config.width > 0 && config.height > 0 {
                    surface.configure(&self.device, config);
                }
            }
        }
    }

    fn wrap_external_texture(
        &self,
        texture: wgpu::Texture,
        view: &wgpu::TextureView,
        nearest: bool,
    ) -> GpuTexture {
        let sampler = if nearest {
            &self.sampler_nearest
        } else {
            &self.sampler_linear
        };
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tessera-external-tex-bg"),
            layout: &self.tex_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        let width = texture.width();
        let height = texture.height();
        let format = texture.format();
        GpuTexture {
            texture,
            bind_group,
            width,
            height,
            nearest,
            format,
        }
    }

    /// Registers an externally created/imported `wgpu::Texture` for zero-copy rendering.
    ///
    /// The caller must ensure the texture was created on `self.wgpu_device()` with
    /// `wgpu::TextureUsages::TEXTURE_BINDING` and a float-filterable format.
    pub fn register_external_texture(&mut self, texture: wgpu::Texture, nearest: bool) -> TextureId {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.register_external_texture_with_view(texture, &view, nearest)
    }

    /// Registers an externally created/imported `wgpu::Texture` using a caller-provided view.
    pub fn register_external_texture_with_view(
        &mut self,
        texture: wgpu::Texture,
        view: &wgpu::TextureView,
        nearest: bool,
    ) -> TextureId {
        let tex = self.wrap_external_texture(texture, view, nearest);
        if let Some(slot_idx) = self.free_textures.pop() {
            self.textures[slot_idx] = Some(tex);
            TextureId(slot_idx)
        } else {
            let id = TextureId(self.textures.len());
            self.textures.push(Some(tex));
            id
        }
    }

    /// Replaces the backing `wgpu::Texture` of an existing external texture slot (no-op for the
    /// built-in font atlas or missing/empty slots).
    pub fn replace_external_texture(
        &mut self,
        id: TextureId,
        texture: wgpu::Texture,
        nearest: bool,
    ) {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.replace_external_texture_with_view(id, texture, &view, nearest);
    }

    /// Replaces the backing `wgpu::Texture` of an existing slot using a caller-provided view.
    pub fn replace_external_texture_with_view(
        &mut self,
        id: TextureId,
        texture: wgpu::Texture,
        view: &wgpu::TextureView,
        nearest: bool,
    ) {
        if id == FONT_ATLAS_TEXTURE_ID {
            return;
        }
        let Some(slot) = self.textures.get(id.0) else {
            return;
        };
        if slot.is_none() {
            return;
        }
        let tex = self.wrap_external_texture(texture, view, nearest);
        self.textures[id.0] = Some(tex);
    }

    /// Imports a zero-copy Vulkan external memory image (`OPAQUE_WIN32` NT handle on Windows or
    /// `OPAQUE_FD` on Linux/Unix) directly into this `Renderer` as a `TextureId`.
    ///
    /// Returns `Err(RenderError::ExternalMemory(_))` if the active `wgpu` backend is not Vulkan
    /// or if the format/handle type is unsupported on the current platform.
    ///
    /// # Safety
    /// The caller must ensure `handle` is a valid, live exported Vulkan memory handle matching
    /// `width`, `height`, and `format`, and that cross-API synchronization (fences/semaphores)
    /// guarantees the producer has finished writing before Tessera samples the texture.
    pub unsafe fn register_vulkan_external_texture(
        &mut self,
        handle: VulkanExternalHandle,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        nearest: bool,
    ) -> Result<TextureId, RenderError> {
        let texture = unsafe { self.import_vulkan_external_texture(handle, width, height, format)? };
        Ok(self.register_external_texture(texture, nearest))
    }

    /// Replaces an existing external texture slot with a newly imported zero-copy Vulkan image.
    ///
    /// # Safety
    /// Same safety requirements as [`Self::register_vulkan_external_texture`].
    pub unsafe fn replace_vulkan_external_texture(
        &mut self,
        id: TextureId,
        handle: VulkanExternalHandle,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        nearest: bool,
    ) -> Result<(), RenderError> {
        let texture = unsafe { self.import_vulkan_external_texture(handle, width, height, format)? };
        self.replace_external_texture(id, texture, nearest);
        Ok(())
    }

    /// Returns the Vulkan physical device UUID/LUID when running on the Vulkan backend.
    pub fn vulkan_device_id(&self) -> Option<VulkanDeviceId> {
        self.vulkan_device_id
    }

    /// Returns `true` if `VK_KHR_external_memory_win32` / `VK_KHR_external_memory_fd`
    /// was enabled on the active `VkDevice`.
    pub fn supports_vulkan_external_memory(&self) -> bool {
        self.vulkan_external_memory_enabled
    }

    unsafe fn import_vulkan_external_texture(
        &self,
        handle: VulkanExternalHandle,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Result<wgpu::Texture, RenderError> {
        use ash::vk;

        if width == 0 || height == 0 {
            return Err(RenderError::ExternalMemory("Texture dimensions must be > 0".into()));
        }

        if !self.vulkan_external_memory_enabled {
            return Err(RenderError::ExternalMemory(
                "Vulkan external memory device extension is not enabled on this VkDevice".into(),
            ));
        }

        #[cfg(windows)]
        let (handle_type, raw_handle) = match handle {
            VulkanExternalHandle::Win32Handle(h) if h != 0 => {
                (vk::ExternalMemoryHandleTypeFlags::OPAQUE_WIN32, h)
            }
            VulkanExternalHandle::Win32Handle(_) => {
                return Err(RenderError::ExternalMemory(
                    "Invalid null Win32 external memory handle".into(),
                ));
            }
            VulkanExternalHandle::OpaqueFd(_) => {
                return Err(RenderError::ExternalMemory(
                    "OPAQUE_FD handles are not supported on Windows; pass Win32Handle".into(),
                ));
            }
        };
        #[cfg(unix)]
        let (handle_type, raw_fd) = match handle {
            VulkanExternalHandle::OpaqueFd(fd) if fd >= 0 => {
                (vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD, fd)
            }
            VulkanExternalHandle::OpaqueFd(_) => {
                return Err(RenderError::ExternalMemory(
                    "Invalid negative OPAQUE_FD external memory descriptor".into(),
                ));
            }
            VulkanExternalHandle::Win32Handle(_) => {
                return Err(RenderError::ExternalMemory(
                    "Win32Handle is not supported on Unix; pass OpaqueFd".into(),
                ));
            }
        };
        #[cfg(not(any(windows, unix)))]
        {
            let _ = handle;
            return Err(RenderError::ExternalMemory(
                "Vulkan external memory import is unsupported on this OS".into(),
            ));
        }

        let vk_format = match format {
            wgpu::TextureFormat::Rgba8Unorm => vk::Format::R8G8B8A8_UNORM,
            wgpu::TextureFormat::Rgba8UnormSrgb => vk::Format::R8G8B8A8_SRGB,
            wgpu::TextureFormat::Bgra8Unorm => vk::Format::B8G8R8A8_UNORM,
            wgpu::TextureFormat::Bgra8UnormSrgb => vk::Format::B8G8R8A8_SRGB,
            wgpu::TextureFormat::Rgba16Float => vk::Format::R16G16B16A16_SFLOAT,
            wgpu::TextureFormat::Rgba32Float => vk::Format::R32G32B32A32_SFLOAT,
            other => {
                return Err(RenderError::ExternalMemory(format!(
                    "Unsupported external texture format: {other:?}"
                )));
            }
        };

        let (hal_tex, wgpu_usage): (wgpu::hal::vulkan::Texture, wgpu::TextureUsages) = unsafe {
            self.device.as_hal::<wgpu::hal::api::Vulkan, _, _>(|hal_dev| {
                let Some(hal_dev) = hal_dev else {
                    return Err(RenderError::ExternalMemory(
                        "Active wgpu backend is not Vulkan".into(),
                    ));
                };
                let raw_dev = hal_dev.raw_device();
                let raw_inst = hal_dev.shared_instance().raw_instance();
                let phys_dev = hal_dev.raw_physical_device();
                let phys_props = raw_inst.get_physical_device_properties(phys_dev);

                // Query external image format capabilities before creating the image to prevent
                // driver crashes (0xC0000005) on unsupported usage/dedicated-allocation combos.
                let full_usage = vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::COLOR_ATTACHMENT
                    | vk::ImageUsageFlags::TRANSFER_SRC
                    | vk::ImageUsageFlags::TRANSFER_DST;
                let sampled_usage =
                    vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;

                let query_ext_props = |usage: vk::ImageUsageFlags| {
                    let mut ext_fmt_info = vk::PhysicalDeviceExternalImageFormatInfo::default()
                        .handle_type(handle_type);
                    let fmt_info = vk::PhysicalDeviceImageFormatInfo2::default()
                        .push_next(&mut ext_fmt_info)
                        .format(vk_format)
                        .ty(vk::ImageType::TYPE_2D)
                        .tiling(vk::ImageTiling::OPTIMAL)
                        .usage(usage)
                        .flags(vk::ImageCreateFlags::empty());
                    let mut ext_fmt_props = vk::ExternalImageFormatProperties::default();
                    let mut fmt_props =
                        vk::ImageFormatProperties2::default().push_next(&mut ext_fmt_props);
                    let res = raw_inst.get_physical_device_image_format_properties2(
                        phys_dev,
                        &fmt_info,
                        &mut fmt_props,
                    );
                    res.map(|()| (fmt_props.image_format_properties, ext_fmt_props.external_memory_properties))
                };

                let (chosen_vk_usage, chosen_hal_uses, chosen_wgpu_usage, ext_mem_props) =
                    if phys_props.api_version >= vk::API_VERSION_1_1 {
                        if let Ok((img_props, ext_props)) = query_ext_props(full_usage) {
                            if width > img_props.max_extent.width
                                || height > img_props.max_extent.height
                            {
                                return Err(RenderError::ExternalMemory(format!(
                                    "External image {width}x{height} exceeds max extent {}x{}",
                                    img_props.max_extent.width, img_props.max_extent.height
                                )));
                            }
                            if !ext_props
                                .external_memory_features
                                .contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
                            {
                                return Err(RenderError::ExternalMemory(
                                    "Vulkan physical device does not support importing this image format/handle".into(),
                                ));
                            }
                            (
                                full_usage,
                                wgpu::hal::TextureUses::RESOURCE
                                    | wgpu::hal::TextureUses::COLOR_TARGET,
                                wgpu::TextureUsages::TEXTURE_BINDING
                                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                                Some(ext_props),
                            )
                        } else if let Ok((img_props, ext_props)) = query_ext_props(sampled_usage) {
                            if width > img_props.max_extent.width
                                || height > img_props.max_extent.height
                            {
                                return Err(RenderError::ExternalMemory(format!(
                                    "External image {width}x{height} exceeds max extent {}x{}",
                                    img_props.max_extent.width, img_props.max_extent.height
                                )));
                            }
                            if !ext_props
                                .external_memory_features
                                .contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
                            {
                                return Err(RenderError::ExternalMemory(
                                    "Vulkan physical device does not support importing this image format/handle".into(),
                                ));
                            }
                            (
                                sampled_usage,
                                wgpu::hal::TextureUses::RESOURCE,
                                wgpu::TextureUsages::TEXTURE_BINDING,
                                Some(ext_props),
                            )
                        } else {
                            return Err(RenderError::ExternalMemory(format!(
                                "External image format {vk_format:?} with handle type {handle_type:?} is unsupported"
                            )));
                        }
                    } else {
                        (
                            full_usage,
                            wgpu::hal::TextureUses::RESOURCE
                                | wgpu::hal::TextureUses::COLOR_TARGET,
                            wgpu::TextureUsages::TEXTURE_BINDING
                                | wgpu::TextureUsages::RENDER_ATTACHMENT,
                            None,
                        )
                    };

                let mut ext_info =
                    vk::ExternalMemoryImageCreateInfo::default().handle_types(handle_type);
                let img_info = vk::ImageCreateInfo::default()
                    .push_next(&mut ext_info)
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(vk_format)
                    .extent(vk::Extent3D {
                        width,
                        height,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(chosen_vk_usage)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED);

                let image = raw_dev
                    .create_image(&img_info, None)
                    .map_err(|e| RenderError::ExternalMemory(format!("vkCreateImage failed: {e}")))?;

                let (reqs, requires_dedicated, prefers_dedicated) =
                    if phys_props.api_version >= vk::API_VERSION_1_1 {
                        let req_info = vk::ImageMemoryRequirementsInfo2::default().image(image);
                        let mut ded_reqs = vk::MemoryDedicatedRequirements::default();
                        let mut reqs2 =
                            vk::MemoryRequirements2::default().push_next(&mut ded_reqs);
                        raw_dev.get_image_memory_requirements2(&req_info, &mut reqs2);
                        (
                            reqs2.memory_requirements,
                            ded_reqs.requires_dedicated_allocation == vk::TRUE,
                            ded_reqs.prefers_dedicated_allocation == vk::TRUE,
                        )
                    } else {
                        (raw_dev.get_image_memory_requirements(image), false, false)
                    };

                if reqs.size == 0 {
                    raw_dev.destroy_image(image, None);
                    return Err(RenderError::ExternalMemory(
                        "Vulkan image reported zero memory requirement size".into(),
                    ));
                }

                let mem_props = raw_inst.get_physical_device_memory_properties(phys_dev);
                let mut chosen_type: Option<u32> = None;
                for i in 0..mem_props.memory_type_count {
                    let allowed = (reqs.memory_type_bits & (1 << i)) != 0;
                    if !allowed {
                        continue;
                    }
                    let flags = mem_props.memory_types[i as usize].property_flags;
                    if flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL) {
                        chosen_type = Some(i);
                        break;
                    }
                    if chosen_type.is_none() {
                        chosen_type = Some(i);
                    }
                }
                let Some(mem_type_idx) = chosen_type else {
                    raw_dev.destroy_image(image, None);
                    return Err(RenderError::ExternalMemory(
                        "No compatible Vulkan memory type for external image".into(),
                    ));
                };

                let dedicated_only = ext_mem_props.is_some_and(|p| {
                    p.external_memory_features
                        .contains(vk::ExternalMemoryFeatureFlags::DEDICATED_ONLY)
                });
                let try_dedicated = dedicated_only || requires_dedicated || prefers_dedicated;

                let try_allocate = |with_dedicated: bool| -> Result<vk::DeviceMemory, vk::Result> {
                    #[cfg(windows)]
                    let mut import_info = vk::ImportMemoryWin32HandleInfoKHR::default()
                        .handle_type(handle_type)
                        .handle(raw_handle as vk::HANDLE);
                    #[cfg(unix)]
                    let mut import_info = vk::ImportMemoryFdInfoKHR::default()
                        .handle_type(handle_type)
                        .fd(raw_fd);

                    let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
                    let mut alloc_info = vk::MemoryAllocateInfo::default()
                        .push_next(&mut import_info)
                        .allocation_size(reqs.size)
                        .memory_type_index(mem_type_idx);
                    if with_dedicated {
                        alloc_info = alloc_info.push_next(&mut dedicated);
                    }
                    raw_dev.allocate_memory(&alloc_info, None)
                };

                let memory = match try_allocate(try_dedicated) {
                    Ok(m) => m,
                    Err(e) if try_dedicated && !dedicated_only && !requires_dedicated => {
                        match try_allocate(false) {
                            Ok(m) => m,
                            Err(e2) => {
                                raw_dev.destroy_image(image, None);
                                return Err(RenderError::ExternalMemory(format!(
                                    "vkAllocateMemory (import) failed (dedicated={e}, non-dedicated={e2})"
                                )));
                            }
                        }
                    }
                    Err(e) => {
                        raw_dev.destroy_image(image, None);
                        return Err(RenderError::ExternalMemory(format!(
                            "vkAllocateMemory (import) failed: {e}"
                        )));
                    }
                };

                if let Err(e) = raw_dev.bind_image_memory(image, memory, 0) {
                    raw_dev.free_memory(memory, None);
                    raw_dev.destroy_image(image, None);
                    return Err(RenderError::ExternalMemory(format!(
                        "vkBindImageMemory failed: {e}"
                    )));
                }

                let hal_desc = wgpu::hal::TextureDescriptor {
                    label: Some("tessera_vulkan_external_texture"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: chosen_hal_uses,
                    memory_flags: wgpu::hal::MemoryFlags::empty(),
                    view_formats: vec![],
                };

                let dev_clone = raw_dev.clone();
                let drop_cb: wgpu::hal::DropCallback = Box::new(move || {
                    dev_clone.destroy_image(image, None);
                    dev_clone.free_memory(memory, None);
                });

                Ok((
                    wgpu::hal::vulkan::Device::texture_from_raw(
                        image,
                        &hal_desc,
                        Some(drop_cb),
                    ),
                    chosen_wgpu_usage,
                ))
            })
        }?;

        let wgpu_desc = wgpu::TextureDescriptor {
            label: Some("tessera_vulkan_external_texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu_usage,
            view_formats: &[],
        };

        Ok(unsafe {
            self.device
                .create_texture_from_hal::<wgpu::hal::api::Vulkan>(hal_tex, &wgpu_desc)
        })
    }

    /// Allocates a new RGBA8 GPU texture (reusing freed slots). Set `nearest = true` for pixel art.
    pub fn create_texture(&mut self, width: u32, height: u32, nearest: bool) -> TextureId {
        let sampler = if nearest {
            &self.sampler_nearest
        } else {
            &self.sampler_linear
        };
        let tex = create_gpu_texture(
            &self.device,
            &self.tex_bgl,
            sampler,
            width.max(1),
            height.max(1),
            nearest,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        );
        if let Some(slot_idx) = self.free_textures.pop() {
            self.textures[slot_idx] = Some(tex);
            TextureId(slot_idx)
        } else {
            let id = TextureId(self.textures.len());
            self.textures.push(Some(tex));
            id
        }
    }

    /// Releases a user-allocated GPU texture and recycles its slot.
    pub fn destroy_texture(&mut self, id: TextureId) {
        if id == FONT_ATLAS_TEXTURE_ID {
            return;
        }
        if let Some(slot) = self.textures.get_mut(id.0) {
            if slot.take().is_some() {
                self.free_textures.push(id.0);
            }
        }
    }

    /// Updates an existing GPU texture's RGBA8 pixel data (auto-resizing if dimensions changed).
    pub fn update_texture(&mut self, id: TextureId, width: u32, height: u32, rgba: &[u8]) {
        let max_dim = self.device.limits().max_texture_dimension_2d;
        let width = width.clamp(1, max_dim);
        let height = height.clamp(1, max_dim);
        let expected = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        if rgba.len() < expected {
            return;
        }
        let Some(Some(slot)) = self.textures.get_mut(id.0) else {
            return;
        };
        if slot.width != width || slot.height != height {
            let sampler = if slot.nearest {
                &self.sampler_nearest
            } else {
                &self.sampler_linear
            };
            *slot = create_gpu_texture(
                &self.device,
                &self.tex_bgl,
                sampler,
                width,
                height,
                slot.nearest,
                slot.format,
            );
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &slot.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &rgba[..expected],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Uploads a tightly packed sub-rectangle (`region_w * region_h * 4` bytes) to an existing RGBA8 texture.
    pub fn update_texture_region(
        &mut self,
        id: TextureId,
        x: u32,
        y: u32,
        region_w: u32,
        region_h: u32,
        rgba: &[u8],
    ) {
        if region_w == 0 || region_h == 0 {
            return;
        }
        let Some(Some(slot)) = self.textures.get(id.0) else {
            return;
        };
        if x >= slot.width || y >= slot.height {
            return;
        }
        let w = region_w.min(slot.width - x);
        let h = region_h.min(slot.height - y);
        let expected = (w as usize)
            .saturating_mul(h as usize)
            .saturating_mul(4);
        if rgba.len() < expected {
            return;
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &slot.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &rgba[..expected],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Registers a custom WGSL fragment shader with validation error capture (never panics on bad WGSL).
    pub fn try_register_fragment_shader(
        &mut self,
        label: &str,
        fragment_wgsl: &str,
    ) -> Result<ShaderId, RenderError> {
        let full_source = format!("{CUSTOM_SHADER_PRELUDE}\n{fragment_wgsl}");
        self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(full_source.into()),
            });

        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[&self.custom_bgl],
                push_constant_ranges: &[],
            });

        let pipeline = create_alpha_pipeline(
            &self.device,
            label,
            &layout,
            &module,
            &[],
            self.format,
        );

        if let Some(err) = pollster::block_on(self.device.pop_error_scope()) {
            return Err(RenderError::ShaderCompile(err.to_string()));
        }

        let id = ShaderId(self.custom_pipelines.len());
        self.custom_pipelines.push(pipeline);
        Ok(id)
    }

    /// Registers a custom WGSL fragment shader (panics with diagnostic if WGSL is invalid).
    pub fn register_fragment_shader(&mut self, label: &str, fragment_wgsl: &str) -> ShaderId {
        self.try_register_fragment_shader(label, fragment_wgsl)
            .unwrap_or_else(|e| panic!("Failed to compile shader `{label}`: {e}"))
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.radial.active = false;
        match &mut self.target {
            RenderTarget::Surface {
                surface, config, ..
            } => {
                config.width = width;
                config.height = height;
                surface.configure(&self.device, config);
            }
            RenderTarget::Offscreen {
                texture,
                view,
                width: w,
                height: h,
            } => {
                if *w != width || *h != height {
                    let (tex, v) = create_offscreen_target(&self.device, width, height, self.format);
                    *texture = tex;
                    *view = v;
                    *w = width;
                    *h = height;
                }
            }
        }
    }

    pub fn surface_size(&self) -> (u32, u32) {
        match &self.target {
            RenderTarget::Surface { config, .. } => (config.width, config.height),
            RenderTarget::Offscreen { width, height, .. } => (*width, *height),
        }
    }

    fn prepare_batches(&mut self, list: &DrawList, time: f32, scale_factor: f32) -> (u32, u32) {
        let (surf_w, surf_h) = self.surface_size();
        self.prepare_batches_for_size(list, surf_w, surf_h, time, scale_factor)
    }

    fn prepare_batches_for_size(
        &mut self,
        list: &DrawList,
        surf_w: u32,
        surf_h: u32,
        time: f32,
        scale_factor: f32,
    ) -> (u32, u32) {
        if surf_w == 0 || surf_h == 0 {
            return (0, 0);
        }

        // Upload dirty R8 font atlas pixels if new glyphs were rasterized this frame.
        if let Some(atlas_pixels) = self.fonts.take_pixels_if_dirty() {
            if let Some(Some(slot)) = self.textures.get(FONT_ATLAS_TEXTURE_ID.0) {
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &slot.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    atlas_pixels,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(ATLAS_SIZE),
                        rows_per_image: Some(ATLAS_SIZE),
                    },
                    wgpu::Extent3d {
                        width: ATLAS_SIZE,
                        height: ATLAS_SIZE,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }

        self.frame_quads.clear();
        self.frame_lines.clear();
        self.frame_tex_insts.clear();
        self.frame_custom_uniforms.clear();
        self.frame_batches.clear();

        for cmd in &list.commands {
            match cmd {
                DrawCommand::Quad(inst) => {
                    let idx = self.frame_quads.len() as u32;
                    self.frame_quads.push(*inst);
                    if let Some(Batch::Quads { count, .. }) = self.frame_batches.last_mut() {
                        *count += 1;
                    } else {
                        self.frame_batches
                            .push(Batch::Quads { start: idx, count: 1 });
                    }
                }
                DrawCommand::Line(inst) => {
                    let idx = self.frame_lines.len() as u32;
                    self.frame_lines.push(*inst);
                    if let Some(Batch::Lines { count, .. }) = self.frame_batches.last_mut() {
                        *count += 1;
                    } else {
                        self.frame_batches
                            .push(Batch::Lines { start: idx, count: 1 });
                    }
                }
                DrawCommand::Textured {
                    texture_id,
                    instance,
                } => {
                    let idx = self.frame_tex_insts.len() as u32;
                    self.frame_tex_insts.push(*instance);
                    if let Some(Batch::Textured {
                        texture_id: prev_id,
                        count,
                        ..
                    }) = self.frame_batches.last_mut()
                    {
                        if *prev_id == *texture_id {
                            *count += 1;
                            continue;
                        }
                    }
                    self.frame_batches.push(Batch::Textured {
                        texture_id: *texture_id,
                        start: idx,
                        count: 1,
                    });
                }
                DrawCommand::CustomShader {
                    shader_id,
                    uniforms,
                    clip_rect,
                } => {
                    let uniform_idx = self.frame_custom_uniforms.len() as u32;
                    self.frame_custom_uniforms.push(*uniforms);
                    self.frame_batches.push(Batch::Custom {
                        shader_id: *shader_id,
                        uniform_idx,
                        clip_rect: *clip_rect,
                    });
                }
            }
        }

        // Grow GPU buffers if needed
        if self.frame_quads.len() > self.quad_instance_capacity {
            let new_cap = self.frame_quads.len().next_power_of_two();
            self.quad_instance_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("tessera-quad-instances"),
                size: (new_cap * std::mem::size_of::<QuadInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.quad_instance_capacity = new_cap;
        }
        if self.frame_lines.len() > self.line_instance_capacity {
            let new_cap = self.frame_lines.len().next_power_of_two();
            self.line_instance_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("tessera-line-instances"),
                size: (new_cap * std::mem::size_of::<LineInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.line_instance_capacity = new_cap;
        }
        if self.frame_tex_insts.len() > self.tex_instance_capacity {
            let new_cap = self.frame_tex_insts.len().next_power_of_two();
            self.tex_instance_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("tessera-tex-instances"),
                size: (new_cap * std::mem::size_of::<TexturedInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.tex_instance_capacity = new_cap;
        }
        if self.frame_custom_uniforms.len() > self.custom_uniform_capacity {
            let new_cap = self.frame_custom_uniforms.len().next_power_of_two();
            let (buf, bg) = create_custom_uniform_buffer(&self.device, &self.custom_bgl, new_cap);
            self.custom_uniform_buf = buf;
            self.custom_uniform_bg = bg;
            self.custom_uniform_capacity = new_cap;
        }

        // Upload frame data
        let globals = QuadGlobals {
            viewport_size: [surf_w as f32, surf_h as f32],
            time,
            scale_factor,
            cursor_pos: list.cursor_phys,
            _pad: [0.0, 0.0],
        };
        self.queue
            .write_buffer(&self.quad_globals_buf, 0, bytemuck::bytes_of(&globals));

        if !self.frame_quads.is_empty() {
            self.queue.write_buffer(
                &self.quad_instance_buf,
                0,
                bytemuck::cast_slice(&self.frame_quads),
            );
        }
        if !self.frame_lines.is_empty() {
            self.queue.write_buffer(
                &self.line_instance_buf,
                0,
                bytemuck::cast_slice(&self.frame_lines),
            );
        }
        if !self.frame_tex_insts.is_empty() {
            self.queue.write_buffer(
                &self.tex_instance_buf,
                0,
                bytemuck::cast_slice(&self.frame_tex_insts),
            );
        }
        if !self.frame_custom_uniforms.is_empty() {
            self.queue.write_buffer(
                &self.custom_uniform_buf,
                0,
                bytemuck::cast_slice(&self.frame_custom_uniforms),
            );
        }
        (surf_w, surf_h)
    }

    fn record_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        clear_rgba: [f32; 4],
        surf_w: u32,
        surf_h: u32,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("tessera-main-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: clear_rgba[0] as f64,
                        g: clear_rgba[1] as f64,
                        b: clear_rgba[2] as f64,
                        a: clear_rgba[3] as f64,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });

        let uniform_stride = std::mem::size_of::<CustomShaderUniforms>() as u32;

        for batch in &self.frame_batches {
            match *batch {
                Batch::Quads { start, count } => {
                    pass.set_pipeline(&self.quad_pipeline);
                    pass.set_bind_group(0, &self.quad_globals_bg, &[]);
                    pass.set_vertex_buffer(0, self.quad_instance_buf.slice(..));
                    pass.draw(0..6, start..(start + count));
                }
                Batch::Lines { start, count } => {
                    pass.set_pipeline(&self.line_pipeline);
                    pass.set_bind_group(0, &self.quad_globals_bg, &[]);
                    pass.set_vertex_buffer(0, self.line_instance_buf.slice(..));
                    pass.draw(0..6, start..(start + count));
                }
                Batch::Textured {
                    texture_id,
                    start,
                    count,
                } => {
                    if let Some(Some(tex)) = self.textures.get(texture_id.0) {
                        pass.set_pipeline(&self.tex_pipeline);
                        pass.set_bind_group(0, &self.quad_globals_bg, &[]);
                        pass.set_bind_group(1, &tex.bind_group, &[]);
                        pass.set_vertex_buffer(0, self.tex_instance_buf.slice(..));
                        pass.draw(0..6, start..(start + count));
                    }
                }
                Batch::Custom {
                    shader_id,
                    uniform_idx,
                    clip_rect,
                } => {
                    if let Some(pipeline) = self.custom_pipelines.get(shader_id.0) {
                        // Hardware scissor clipping guarantees custom WGSL shaders never overflow scroll/clip boxes.
                        let mut scissor_applied = false;
                        if clip_rect[2] >= 0.0 {
                            let x0 = clip_rect[0].floor().clamp(0.0, surf_w as f32) as u32;
                            let y0 = clip_rect[1].floor().clamp(0.0, surf_h as f32) as u32;
                            let x1 = (clip_rect[0] + clip_rect[2])
                                .ceil()
                                .clamp(0.0, surf_w as f32) as u32;
                            let y1 = (clip_rect[1] + clip_rect[3])
                                .ceil()
                                .clamp(0.0, surf_h as f32) as u32;
                            if x1 <= x0 || y1 <= y0 {
                                continue;
                            }
                            pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
                            scissor_applied = true;
                        }
                        let offset = uniform_idx * uniform_stride;
                        pass.set_pipeline(pipeline);
                        pass.set_bind_group(0, &self.custom_uniform_bg, &[offset]);
                        pass.draw(0..6, 0..1);
                        if scissor_applied {
                            pass.set_scissor_rect(0, 0, surf_w, surf_h);
                        }
                    }
                }
            }
        }
    }

    /// Snapshots `old_list` into an offscreen GPU texture and starts a circular radial reveal
    /// expanding from `origin_logical` over `duration` seconds (`0.42s` matches the design spec).
    pub fn begin_radial_transition(
        &mut self,
        old_list: &DrawList,
        origin_logical: Point,
        duration: f32,
        time: f32,
        scale_factor: f32,
    ) {
        let (surf_w, surf_h) = self.prepare_batches(old_list, time, scale_factor);
        if surf_w == 0 || surf_h == 0 {
            return;
        }
        if self.radial.tex.is_none() || self.radial.tex_size != (surf_w, surf_h) {
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("tessera-radial-old-snapshot"),
                size: wgpu::Extent3d {
                    width: surf_w,
                    height: surf_h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("tessera-radial-bg"),
                layout: &self.radial_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler_linear),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.radial_uniform_buf.as_entire_binding(),
                    },
                ],
            });
            self.radial.tex = Some(tex);
            self.radial.view = Some(view);
            self.radial.bind_group = Some(bind_group);
            self.radial.tex_size = (surf_w, surf_h);
        }

        let clear = old_list.clear_color.to_linear_array();
        if let Some(old_view) = self.radial.view.as_ref() {
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("tessera-radial-snapshot-encoder"),
                });
            self.record_pass(&mut encoder, old_view, clear, surf_w, surf_h);
            self.queue.submit(std::iter::once(encoder.finish()));
        }

        self.radial.origin_logical = origin_logical;
        self.radial.elapsed = 0.0;
        self.radial.duration = duration.max(0.05);
        self.radial.active = true;
    }

    /// Advances the active radial transition by `dt` seconds. Returns `true` while still animating.
    pub fn step_radial_transition(&mut self, dt: f32) -> bool {
        if !self.radial.active {
            return false;
        }
        self.radial.elapsed += dt.max(0.0);
        if self.radial.elapsed >= self.radial.duration {
            self.radial.active = false;
            return false;
        }
        true
    }

    pub fn is_radial_transition_active(&self) -> bool {
        self.radial.active
    }

    pub fn cancel_radial_transition(&mut self) {
        self.radial.active = false;
    }

    fn record_radial_overlay(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        surf_w: u32,
        surf_h: u32,
        scale_factor: f32,
    ) {
        if !self.radial.active {
            return;
        }
        let Some(bg) = self.radial.bind_group.as_ref() else {
            return;
        };
        let raw_t = (self.radial.elapsed / self.radial.duration.max(0.05)).clamp(0.0, 1.0);
        let t = cubic_bezier_oneui(raw_t);
        let w = surf_w as f32;
        let h = surf_h as f32;
        let ox = (self.radial.origin_logical.x * scale_factor).clamp(0.0, w);
        let oy = (self.radial.origin_logical.y * scale_factor).clamp(0.0, h);
        let max_r = ox.max(w - ox).hypot(oy.max(h - oy));
        let uniforms = RadialTransitionUniforms {
            origin_px: [ox, oy],
            radius_px: t * max_r,
            feather_px: 1.5 * scale_factor.max(1.0),
            surf_size: [w, h],
            _pad: [0.0, 0.0],
        };
        self.queue
            .write_buffer(&self.radial_uniform_buf, 0, bytemuck::bytes_of(&uniforms));

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("tessera-radial-overlay-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.radial_pipeline);
        pass.set_bind_group(0, bg, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Creates a secondary window surface sharing this `Renderer`'s device, pipelines,
    /// font atlas, and registered GPU textures.
    pub fn create_secondary_surface(
        &self,
        window: Arc<Window>,
        transparent: bool,
        present_mode: PresentMode,
    ) -> Result<SecondarySurface, RenderError> {
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);
        let surface = self
            .instance
            .create_surface(window)
            .map_err(|e| RenderError::SurfaceCreation(e.to_string()))?;
        let caps = surface.get_capabilities(&self.adapter);
        let format = if caps.formats.contains(&self.format) {
            self.format
        } else {
            caps.formats
                .iter()
                .copied()
                .find(|f| f.is_srgb())
                .unwrap_or(caps.formats[0])
        };
        let alpha_mode = pick_alpha_mode(&caps.alpha_modes, transparent);
        let pm = pick_present_mode(&caps.present_modes, present_mode);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: pm,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&self.device, &config);
        Ok(SecondarySurface {
            surface,
            config,
            supported_alpha_modes: caps.alpha_modes,
            width,
            height,
        })
    }

    /// Resizes and reconfigures a [`SecondarySurface`].
    pub fn resize_secondary_surface(
        &self,
        sec: &mut SecondarySurface,
        width: u32,
        height: u32,
    ) {
        let w = width.max(1);
        let h = height.max(1);
        if w == sec.width && h == sec.height {
            return;
        }
        sec.width = w;
        sec.height = h;
        sec.config.width = w;
        sec.config.height = h;
        sec.surface.configure(&self.device, &sec.config);
    }

    /// Renders a `DrawList` directly into a [`SecondarySurface`] sharing all GPU assets.
    pub fn render_to_secondary_surface(
        &mut self,
        sec: &mut SecondarySurface,
        list: &DrawList,
        time: f32,
        scale_factor: f32,
    ) {
        let (surf_w, surf_h) =
            self.prepare_batches_for_size(list, sec.width, sec.height, time, scale_factor);
        if surf_w == 0 || surf_h == 0 {
            return;
        }
        let frame = match sec.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                sec.surface.configure(&self.device, &sec.config);
                return;
            }
            Err(_) => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let transparent = matches!(
            sec.config.alpha_mode,
            wgpu::CompositeAlphaMode::PreMultiplied | wgpu::CompositeAlphaMode::PostMultiplied
        ) && sec
            .supported_alpha_modes
            .iter()
            .any(|m| *m == sec.config.alpha_mode);
        let clear = if transparent {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            let c = list.clear_color.to_linear_array();
            [c[0], c[1], c[2], 1.0]
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("tessera-secondary-encoder"),
            });
        self.record_pass(&mut encoder, &view, clear, surf_w, surf_h);
        self.queue.submit(std::iter::once(encoder.finish()));
        frame.present();
    }

    pub fn render(&mut self, list: &DrawList, time: f32, scale_factor: f32) {
        let (surf_w, surf_h) = self.prepare_batches(list, time, scale_factor);
        if surf_w == 0 || surf_h == 0 {
            return;
        }

        let (frame, alpha_mode) = match &self.target {
            RenderTarget::Surface {
                surface, config, ..
            } => {
                let f = match surface.get_current_texture() {
                    Ok(f) => f,
                    Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                        surface.configure(&self.device, config);
                        return;
                    }
                    Err(wgpu::SurfaceError::Timeout | wgpu::SurfaceError::OutOfMemory) => return,
                    Err(_) => return,
                };
                (f, config.alpha_mode)
            }
            RenderTarget::Offscreen { .. } => return,
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let clear = list.clear_color.to_linear_array();
        let clear_premul = if alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied {
            [
                clear[0] * clear[3],
                clear[1] * clear[3],
                clear[2] * clear[3],
                clear[3],
            ]
        } else {
            clear
        };

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("tessera-frame-encoder"),
            });
        self.record_pass(&mut encoder, &view, clear_premul, surf_w, surf_h);
        self.record_radial_overlay(&mut encoder, &view, surf_w, surf_h, scale_factor);
        self.queue.submit(std::iter::once(encoder.finish()));
        frame.present();
    }

    /// Renders `list` into the offscreen target and reads back tightly-packed RGBA8 pixels (`width * height * 4`).
    pub fn render_to_rgba(
        &mut self,
        list: &DrawList,
        time: f32,
        scale_factor: f32,
    ) -> Result<Vec<u8>, RenderError> {
        let (surf_w, surf_h) = self.prepare_batches(list, time, scale_factor);
        if surf_w == 0 || surf_h == 0 {
            return Err(RenderError::OffscreenReadback("Zero-sized target".into()));
        }

        let RenderTarget::Offscreen {
            texture,
            view,
            width,
            height,
        } = &self.target
        else {
            return Err(RenderError::OffscreenReadback(
                "Renderer was not created with `Renderer::new_headless`".into(),
            ));
        };
        let width = *width;
        let height = *height;

        let unpadded_bpr = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let buf_size = padded_bpr as u64 * height as u64;

        let readback_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tessera-offscreen-readback"),
            size: buf_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let clear = list.clear_color.to_linear_array();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("tessera-offscreen-encoder"),
            });
        self.record_pass(&mut encoder, view, clear, width, height);
        self.record_radial_overlay(&mut encoder, view, width, height, scale_factor);

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback_buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = readback_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| RenderError::OffscreenReadback(e.to_string()))?
            .map_err(|e| RenderError::OffscreenReadback(format!("{e:?}")))?;

        let mapped = slice.get_mapped_range();
        let mut rgba = Vec::with_capacity((unpadded_bpr * height) as usize);
        for row in 0..height as usize {
            let start = row * padded_bpr as usize;
            rgba.extend_from_slice(&mapped[start..start + unpadded_bpr as usize]);
        }
        drop(mapped);
        readback_buf.unmap();
        Ok(rgba)
    }

    /// Renders `list` silently offscreen and saves the result as a PNG file on disk.
    pub fn save_png(
        &mut self,
        path: impl AsRef<Path>,
        list: &DrawList,
        time: f32,
        scale_factor: f32,
    ) -> Result<(), RenderError> {
        let (w, h) = self.surface_size();
        let rgba = self.render_to_rgba(list, time, scale_factor)?;
        write_png_rgba(path, w, h, &rgba).map_err(|e| RenderError::Io(e.to_string()))
    }
}

fn create_offscreen_target(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("tessera-offscreen-color"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

fn pick_present_mode(
    supported: &[wgpu::PresentMode],
    requested: PresentMode,
) -> wgpu::PresentMode {
    match requested {
        PresentMode::AutoVsync => wgpu::PresentMode::AutoVsync,
        PresentMode::AutoNoVsync => wgpu::PresentMode::AutoNoVsync,
        PresentMode::Fifo => wgpu::PresentMode::Fifo,
        PresentMode::Mailbox => {
            if supported.contains(&wgpu::PresentMode::Mailbox) {
                wgpu::PresentMode::Mailbox
            } else if supported.contains(&wgpu::PresentMode::Immediate) {
                wgpu::PresentMode::Immediate
            } else {
                wgpu::PresentMode::AutoVsync
            }
        }
        PresentMode::Immediate => {
            if supported.contains(&wgpu::PresentMode::Immediate) {
                wgpu::PresentMode::Immediate
            } else {
                wgpu::PresentMode::AutoNoVsync
            }
        }
    }
}

fn pick_alpha_mode(
    modes: &[wgpu::CompositeAlphaMode],
    transparent: bool,
) -> wgpu::CompositeAlphaMode {
    if transparent {
        // Prefer PostMultiplied because fragment shaders output straight alpha;
        // fall back to PreMultiplied if PostMultiplied is unsupported.
        modes
            .iter()
            .copied()
            .find(|m| *m == wgpu::CompositeAlphaMode::PostMultiplied)
            .or_else(|| {
                modes
                    .iter()
                    .copied()
                    .find(|m| *m == wgpu::CompositeAlphaMode::PreMultiplied)
            })
            .unwrap_or(modes[0])
    } else {
        modes
            .iter()
            .copied()
            .find(|m| *m == wgpu::CompositeAlphaMode::Opaque)
            .unwrap_or(modes[0])
    }
}

fn create_alpha_pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    buffers: &[wgpu::VertexBufferLayout<'_>],
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers,
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn create_gpu_texture(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    width: u32,
    height: u32,
    nearest: bool,
    format: wgpu::TextureFormat,
) -> GpuTexture {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("tessera-dynamic-texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tessera-tex-bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    GpuTexture {
        texture,
        bind_group,
        width,
        height,
        nearest,
        format,
    }
}

fn create_custom_uniform_buffer(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    capacity: usize,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let stride = std::mem::size_of::<CustomShaderUniforms>() as u64;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("tessera-custom-shader-uniforms"),
        size: capacity as u64 * stride,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tessera-custom-shader-bg"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &buf,
                offset: 0,
                size: wgpu::BufferSize::new(stride),
            }),
        }],
    });
    (buf, bg)
}

/// Solves `cubic-bezier(0.22, 0.25, 0.0, 1.0)` (One UI / preview.html radial reveal curve)
/// using Newton-Raphson iterations.
fn cubic_bezier_oneui(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.0 || x >= 1.0 {
        return x;
    }
    let (x1, y1, x2, y2) = (0.22f32, 0.25f32, 0.0f32, 1.0f32);
    let mut t = x;
    for _ in 0..8 {
        let inv = 1.0 - t;
        let bx = 3.0 * inv * inv * t * x1 + 3.0 * inv * t * t * x2 + t * t * t;
        let dbx = 3.0 * inv * inv * x1 + 6.0 * inv * t * (x2 - x1) + 3.0 * t * t * (1.0 - x2);
        if dbx.abs() < 1e-5 {
            break;
        }
        t = (t - (bx - x) / dbx).clamp(0.0, 1.0);
    }
    let inv = 1.0 - t;
    (3.0 * inv * inv * t * y1 + 3.0 * inv * t * t * y2 + t * t * t).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::painter::Painter;
    use tessera_core::Color;

    #[test]
    fn radial_transition_blends_old_and_new_and_settles() {
        let mut renderer = Renderer::new_headless(128, 128).expect("headless renderer");
        let mut old_list = DrawList::new();
        {
            let mut p = Painter::new(
                &mut old_list,
                &mut renderer.fonts,
                (128, 128),
                1.0,
                Point::ZERO,
                0.0,
            );
            p.clear(Color::hex(0xFFFFFF));
        }

        let mut new_list = DrawList::new();
        {
            let mut p = Painter::new(
                &mut new_list,
                &mut renderer.fonts,
                (128, 128),
                1.0,
                Point::ZERO,
                0.0,
            );
            p.clear(Color::hex(0x11131B));
        }

        renderer.begin_radial_transition(&old_list, Point::new(0.0, 0.0), 0.40, 0.0, 1.0);
        assert!(renderer.is_radial_transition_active());
        assert!(renderer.step_radial_transition(0.08));

        let rgba = renderer
            .render_to_rgba(&new_list, 0.08, 1.0)
            .expect("radial frame readback");
        // Origin pixel (0,0) must already be the new dark theme.
        let origin_r = rgba[0];
        // Opposite corner (127,127) must still be the old bright theme snapshot.
        let corner_idx = ((127 * 128) + 127) * 4;
        let corner_r = rgba[corner_idx];
        assert!(origin_r < 40, "expected dark new theme at origin, got {origin_r}");
        assert!(corner_r > 220, "expected light old theme at corner, got {corner_r}");

        // Stepping past duration settles cleanly.
        assert!(!renderer.step_radial_transition(0.40));
        assert!(!renderer.is_radial_transition_active());
    }

    #[test]
    fn pick_present_mode_falls_back_gracefully() {
        assert_eq!(
            pick_present_mode(&[wgpu::PresentMode::Fifo], PresentMode::AutoVsync),
            wgpu::PresentMode::AutoVsync
        );
        assert_eq!(
            pick_present_mode(&[wgpu::PresentMode::Fifo], PresentMode::AutoNoVsync),
            wgpu::PresentMode::AutoNoVsync
        );
        assert_eq!(
            pick_present_mode(&[wgpu::PresentMode::Fifo], PresentMode::Fifo),
            wgpu::PresentMode::Fifo
        );
        assert_eq!(
            pick_present_mode(
                &[wgpu::PresentMode::Fifo, wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate],
                PresentMode::Mailbox
            ),
            wgpu::PresentMode::Mailbox
        );
        assert_eq!(
            pick_present_mode(
                &[wgpu::PresentMode::Fifo, wgpu::PresentMode::Immediate],
                PresentMode::Mailbox
            ),
            wgpu::PresentMode::Immediate
        );
        assert_eq!(
            pick_present_mode(&[wgpu::PresentMode::Fifo], PresentMode::Mailbox),
            wgpu::PresentMode::AutoVsync
        );
        assert_eq!(
            pick_present_mode(
                &[wgpu::PresentMode::Fifo, wgpu::PresentMode::Immediate],
                PresentMode::Immediate
            ),
            wgpu::PresentMode::Immediate
        );
        assert_eq!(
            pick_present_mode(&[wgpu::PresentMode::Fifo], PresentMode::Immediate),
            wgpu::PresentMode::AutoNoVsync
        );
    }

    #[test]
    fn register_and_replace_external_texture_zero_copy() {
        let mut renderer = Renderer::new_headless(16, 16).expect("headless renderer");

        let make_solid_tex = |renderer: &Renderer, rgba: [u8; 4]| {
            let tex = renderer.wgpu_device().create_texture(&wgpu::TextureDescriptor {
                label: Some("ext-test-tex"),
                size: wgpu::Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let pixels = rgba.repeat(16);
            renderer.wgpu_queue().write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * 4),
                    rows_per_image: Some(4),
                },
                wgpu::Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
            );
            tex
        };

        let red_tex = make_solid_tex(&renderer, [255, 0, 0, 255]);
        let id = renderer.register_external_texture(red_tex, true);

        let mut list = DrawList::new();
        {
            let mut p = Painter::new(
                &mut list,
                &mut renderer.fonts,
                (16, 16),
                1.0,
                Point::ZERO,
                0.0,
            );
            p.clear(Color::hex(0x000000));
            p.texture(id, tessera_core::Rect::new(0.0, 0.0, 16.0, 16.0), 0.0, Color::WHITE);
        }
        let rgba = renderer.render_to_rgba(&list, 0.0, 1.0).expect("readback red");
        assert!(rgba[0] > 220 && rgba[1] < 20 && rgba[2] < 20, "expected red, got {:?}", &rgba[..4]);

        let green_tex = make_solid_tex(&renderer, [0, 255, 0, 255]);
        renderer.replace_external_texture(id, green_tex, true);
        let rgba = renderer.render_to_rgba(&list, 0.0, 1.0).expect("readback green");
        assert!(rgba[0] < 20 && rgba[1] > 220 && rgba[2] < 20, "expected green, got {:?}", &rgba[..4]);
    }

    #[test]
    fn parse_hex_bytes_for_luid_and_uuid_matching() {
        let luid = parse_hex_bytes::<8>("0123456789abcdef").expect("valid 8-byte LUID");
        assert_eq!(luid, [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]);
        let uuid = parse_hex_bytes::<16>("00112233-4455-6677-8899-aabbccddeeff").expect("valid UUID");
        assert_eq!(uuid[0], 0x00);
        assert_eq!(uuid[15], 0xff);
        assert!(parse_hex_bytes::<8>("too-short").is_none());
        assert!(parse_hex_bytes::<8>("zzzzzzzzzzzzzzzz").is_none());
    }

    #[test]
    fn vulkan_external_memory_rejects_invalid_inputs_safely() {
        let mut renderer = Renderer::new_headless(16, 16).expect("headless renderer");
        // Zero dimensions must return Err instead of crashing drivers
        let err_dim = unsafe {
            renderer.register_vulkan_external_texture(
                VulkanExternalHandle::Win32Handle(123),
                0,
                16,
                wgpu::TextureFormat::Rgba8Unorm,
                true,
            )
        };
        assert!(matches!(err_dim, Err(RenderError::ExternalMemory(_))));

        // Null handle must return Err instead of dereferencing 0x0 in driver (0xC0000005)
        let err_null = unsafe {
            renderer.register_vulkan_external_texture(
                VulkanExternalHandle::Win32Handle(0),
                16,
                16,
                wgpu::TextureFormat::Rgba8Unorm,
                true,
            )
        };
        assert!(matches!(err_null, Err(RenderError::ExternalMemory(_))));
    }
}
