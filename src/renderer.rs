use crate::arm_physics::{HandPose, LaserPose};
use crate::ink::{InkCanvas, Point};
use crate::pointer_style::HandAsset;
use crate::typewriter::{
    StripPhase, TypeStrip, TypewriterOverlay, CELL_ADVANCE_PX, FONT_SIZE_PX, STRIP_PAD_X,
    STRIP_PAD_Y,
};
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use wgpu::util::DeviceExt;
use winit::window::Window;

const OVERLAY_WGSL: &str = r#"
struct Uniforms {
    screen_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> u: Uniforms;

struct ColorVertexIn {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) aa: vec4<f32>, // xy: local offset in px, z: radius in px (<=0 disables AA), w: extra feather px
};

struct ColorVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) aa: vec4<f32>,
};

@vertex
fn vs_color(in: ColorVertexIn) -> ColorVertexOut {
    let ndc_x = (in.pos.x / u.screen_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / u.screen_size.y) * 2.0;
    var out: ColorVertexOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.color = in.color;
    out.aa = in.aa;
    return out;
}

@fragment
fn fs_color(in: ColorVertexOut) -> @location(0) vec4<f32> {
    var a = in.color.a;
    if (in.aa.z > 0.0) {
        let d = length(in.aa.xy);
        let fw = max(fwidth(d), 0.75) + in.aa.w;
        let cov = 1.0 - smoothstep(in.aa.z - fw, in.aa.z + fw, d);
        a = a * cov;
    }
    // Output premultiplied alpha for clean desktop compositing.
    return vec4<f32>(in.color.rgb * a, a);
}

struct TexVertexIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) params: vec4<f32>, // x: is_shadow, y: shadow_opacity, z: blur_px, w: unused
};

struct TexVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) params: vec4<f32>,
};

@group(1) @binding(0)
var hand_tex: texture_2d<f32>;
@group(1) @binding(1)
var hand_sampler: sampler;

@vertex
fn vs_tex(in: TexVertexIn) -> TexVertexOut {
    let ndc_x = (in.pos.x / u.screen_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / u.screen_size.y) * 2.0;
    var out: TexVertexOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = in.uv;
    out.params = in.params;
    return out;
}

@fragment
fn fs_tex(in: TexVertexOut) -> @location(0) vec4<f32> {
    if (in.params.x > 0.5) {
        let tex_dims = vec2<f32>(textureDimensions(hand_tex));
        let off = vec2<f32>(in.params.z) / max(tex_dims, vec2<f32>(1.0));
        var a = textureSample(hand_tex, hand_sampler, in.uv).a * 0.28;
        a += textureSample(hand_tex, hand_sampler, in.uv + vec2<f32>(off.x, 0.0)).a * 0.14;
        a += textureSample(hand_tex, hand_sampler, in.uv - vec2<f32>(off.x, 0.0)).a * 0.14;
        a += textureSample(hand_tex, hand_sampler, in.uv + vec2<f32>(0.0, off.y)).a * 0.14;
        a += textureSample(hand_tex, hand_sampler, in.uv - vec2<f32>(0.0, off.y)).a * 0.14;
        a += textureSample(hand_tex, hand_sampler, in.uv + off * 0.7).a * 0.04;
        a += textureSample(hand_tex, hand_sampler, in.uv - off * 0.7).a * 0.04;
        a += textureSample(hand_tex, hand_sampler, in.uv + vec2<f32>(off.x, -off.y) * 0.7).a * 0.04;
        a += textureSample(hand_tex, hand_sampler, in.uv + vec2<f32>(-off.x, off.y) * 0.7).a * 0.04;
        let out_a = clamp(a * in.params.y, 0.0, 1.0);
        return vec4<f32>(0.0, 0.0, 0.0, out_a);
    }
    let c = textureSample(hand_tex, hand_sampler, in.uv);
    return vec4<f32>(c.rgb * c.a, c.a);
}

struct GlyphVertexIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct GlyphVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_glyph(in: GlyphVertexIn) -> GlyphVertexOut {
    let ndc_x = (in.pos.x / u.screen_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / u.screen_size.y) * 2.0;
    var out: GlyphVertexOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

@fragment
fn fs_glyph(in: GlyphVertexOut) -> @location(0) vec4<f32> {
    let cov = textureSample(hand_tex, hand_sampler, in.uv).r;
    let a = cov * in.color.a;
    return vec4<f32>(in.color.rgb * a, a);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    screen_size: [f32; 2],
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ColorVertex {
    pos: [f32; 2],
    color: [f32; 4],
    aa: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TexVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlyphVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

const ATLAS_SIZE: u32 = 2048;
const ATLAS_RASTER_PX: f32 = FONT_SIZE_PX * 2.0; // 2x HiDPI rasterization

#[derive(Clone, Copy)]
struct CachedGlyph {
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    /// Bounding box offset relative to glyph pen origin (logical px).
    min_x: f32,
    min_y: f32,
    w: f32,
    h: f32,
    /// Logical horizontal advance of this glyph (for centering in cell).
    advance: f32,
    empty: bool,
}

struct GlyphAtlas {
    font: FontVec,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    cache: HashMap<char, CachedGlyph>,
    cursor_x: u32,
    cursor_y: u32,
    row_h: u32,
    ascent_logical: f32,
}

impl GlyphAtlas {
    fn new(
        gpu: &GpuContext,
        tex_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) -> Self {
        let font = load_typewriter_font();
        let scaled = font.as_scaled(PxScale::from(ATLAS_RASTER_PX));
        let ascent_logical = scaled.ascent() * 0.5;

        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("typewriter-glyph-atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("typewriter-glyph-atlas-bg"),
            layout: tex_layout,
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

        Self {
            font,
            texture,
            bind_group,
            cache: HashMap::new(),
            cursor_x: 2,
            cursor_y: 2,
            row_h: 0,
            ascent_logical,
        }
    }

    fn get_or_rasterize(&mut self, gpu: &GpuContext, ch: char) -> CachedGlyph {
        if let Some(&cached) = self.cache.get(&ch) {
            return cached;
        }

        let gid = self.font.glyph_id(ch);
        let scaled = self.font.as_scaled(PxScale::from(ATLAS_RASTER_PX));
        let advance = scaled.h_advance(gid) * 0.5;
        let glyph = gid.with_scale_and_position(
            PxScale::from(ATLAS_RASTER_PX),
            ab_glyph::point(0.0, 0.0),
        );

        let Some(outlined) = self.font.outline_glyph(glyph) else {
            let empty = CachedGlyph {
                u0: 0.0,
                v0: 0.0,
                u1: 0.0,
                v1: 0.0,
                min_x: 0.0,
                min_y: 0.0,
                w: 0.0,
                h: 0.0,
                advance,
                empty: true,
            };
            self.cache.insert(ch, empty);
            return empty;
        };

        let bb = outlined.px_bounds();
        let gw = (bb.width().ceil() as u32).max(1);
        let gh = (bb.height().ceil() as u32).max(1);

        if self.cursor_x + gw + 2 >= ATLAS_SIZE {
            self.cursor_x = 2;
            self.cursor_y += self.row_h + 2;
            self.row_h = 0;
        }
        if self.cursor_y + gh + 2 >= ATLAS_SIZE {
            // Atlas full; clear cache and reuse from top.
            self.cache.clear();
            self.cursor_x = 2;
            self.cursor_y = 2;
            self.row_h = 0;
        }

        let mut pixels = vec![0u8; (gw * gh) as usize];
        outlined.draw(|x, y, cov| {
            let idx = (y * gw + x) as usize;
            if idx < pixels.len() {
                // Slightly punchy ink curve for crisp mechanical typewriter edges.
                let c = cov.clamp(0.0, 1.0).powf(0.86);
                pixels[idx] = (c * 255.0).round() as u8;
            }
        });

        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: self.cursor_x,
                    y: self.cursor_y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(gw),
                rows_per_image: Some(gh),
            },
            wgpu::Extent3d {
                width: gw,
                height: gh,
                depth_or_array_layers: 1,
            },
        );

        let inv = 1.0 / ATLAS_SIZE as f32;
        let entry = CachedGlyph {
            u0: self.cursor_x as f32 * inv,
            v0: self.cursor_y as f32 * inv,
            u1: (self.cursor_x + gw) as f32 * inv,
            v1: (self.cursor_y + gh) as f32 * inv,
            min_x: bb.min.x * 0.5,
            min_y: bb.min.y * 0.5,
            w: gw as f32 * 0.5,
            h: gh as f32 * 0.5,
            advance,
            empty: false,
        };

        self.cursor_x += gw + 2;
        self.row_h = self.row_h.max(gh);
        self.cache.insert(ch, entry);
        entry
    }
}

fn load_typewriter_font() -> FontVec {
    let candidates: &[&str] = &[
        #[cfg(target_os = "macos")]
        "/System/Library/Fonts/Supplemental/Courier New Bold.ttf",
        #[cfg(target_os = "macos")]
        "/System/Library/Fonts/Supplemental/Andale Mono.ttf",
        #[cfg(target_os = "windows")]
        "C:\\Windows\\Fonts\\courbd.ttf",
        #[cfg(target_os = "windows")]
        "C:\\Windows\\Fonts\\consolab.ttf",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/truetype/liberation/LiberationMono-Bold.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if let Ok(font) = FontVec::try_from_vec(bytes) {
                return font;
            }
        }
    }
    // Always-available built-in fallback bundled in egui (Hack monospace).
    let defs = egui::FontDefinitions::default();
    if let Some(data) = defs.font_data.get("Hack") {
        if let Ok(font) = FontVec::try_from_vec(data.font.as_ref().to_vec()) {
            return font;
        }
    }
    let first = defs
        .font_data
        .values()
        .next()
        .expect("egui default font data");
    FontVec::try_from_vec(first.font.as_ref().to_vec()).expect("valid fallback font")
}

pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl GpuContext {
    pub fn new_for_window(window: Arc<Window>) -> Result<(Self, wgpu::Surface<'static>), String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let surface = instance
            .create_surface(window)
            .map_err(|e| format!("create_surface: {e}"))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| "No suitable GPU adapter found".to_string())?;
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("tinytypehand-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .map_err(|e| format!("request_device: {e}"))?;

        Ok((
            Self {
                instance,
                adapter,
                device,
                queue,
            },
            surface,
        ))
    }

    pub fn surface_config(
        &self,
        surface: &wgpu::Surface<'_>,
        width: u32,
        height: u32,
        transparent: bool,
        prefer_srgb: bool,
    ) -> wgpu::SurfaceConfiguration {
        let caps = surface.get_capabilities(&self.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb() == prefer_srgb)
            .unwrap_or(caps.formats[0]);
        let alpha_mode = if transparent {
            if caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
            {
                wgpu::CompositeAlphaMode::PreMultiplied
            } else if caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PostMultiplied)
            {
                wgpu::CompositeAlphaMode::PostMultiplied
            } else {
                caps.alpha_modes[0]
            }
        } else {
            caps.alpha_modes[0]
        };
        wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode: if transparent && caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
                wgpu::PresentMode::Mailbox
            } else {
                wgpu::PresentMode::Fifo
            },
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        }
    }
}

pub struct OverlayRenderer {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    color_pipeline: wgpu::RenderPipeline,
    tex_pipeline: wgpu::RenderPipeline,
    glyph_pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    tex_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    glyph_atlas: GlyphAtlas,
    hand_bind_group: Option<wgpu::BindGroup>,
    loaded_style_id: Option<String>,
    loaded_tex_height: u32,
}

impl OverlayRenderer {
    pub fn new(
        gpu: &GpuContext,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Self {
        let config = gpu.surface_config(&surface, width, height, true, true);
        surface.configure(&gpu.device, &config);

        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("overlay-shader"),
                source: wgpu::ShaderSource::Wgsl(OVERLAY_WGSL.into()),
            });

        let uniform_buffer = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("overlay-uniforms"),
                contents: bytemuck::bytes_of(&Uniforms {
                    screen_size: [width.max(1) as f32, height.max(1) as f32],
                    _pad: [0.0, 0.0],
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });

        let uniform_layout =
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("overlay-uniform-layout"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    }],
                });

        let uniform_bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("overlay-uniform-bg"),
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let tex_bind_group_layout =
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("overlay-tex-layout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                multisampled: false,
                                view_dimension: wgpu::TextureViewDimension::D2,
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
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

        let premul_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };

        let color_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("color-pipeline-layout"),
                bind_group_layouts: &[&uniform_layout],
                push_constant_ranges: &[],
            });

        let color_pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("color-pipeline"),
                layout: Some(&color_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_color"),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<ColorVertex>() as wgpu::BufferAddress,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4, 2 => Float32x4],
                    }],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_color"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend: Some(premul_blend),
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

        let tex_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("tex-pipeline-layout"),
                bind_group_layouts: &[&uniform_layout, &tex_bind_group_layout],
                push_constant_ranges: &[],
            });

        let tex_pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("tex-pipeline"),
                layout: Some(&tex_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_tex"),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<TexVertex>() as wgpu::BufferAddress,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x2,
                            1 => Float32x2,
                            2 => Float32x4
                        ],
                    }],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_tex"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend: Some(premul_blend),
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

        let glyph_pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("glyph-pipeline"),
                layout: Some(&tex_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_glyph"),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<GlyphVertex>() as wgpu::BufferAddress,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x2,
                            1 => Float32x2,
                            2 => Float32x4
                        ],
                    }],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_glyph"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend: Some(premul_blend),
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

        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("hand-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let glyph_atlas = GlyphAtlas::new(gpu, &tex_bind_group_layout, &sampler);

        Self {
            surface,
            config,
            color_pipeline,
            tex_pipeline,
            glyph_pipeline,
            uniform_buffer,
            uniform_bind_group,
            tex_bind_group_layout,
            sampler,
            glyph_atlas,
            hand_bind_group: None,
            loaded_style_id: None,
            loaded_tex_height: 0,
        }
    }

    pub fn resize(&mut self, gpu: &GpuContext, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        if self.config.width == width && self.config.height == height {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&gpu.device, &self.config);
    }

    pub fn ensure_hand_texture(
        &mut self,
        gpu: &GpuContext,
        style_id: &str,
        asset: &HandAsset,
        target_height: u32,
    ) {
        let (src_w, src_h) = asset.rgba.dimensions();
        // Quantize target height to 64px steps like TinyHand's updateDisplayImage to avoid
        // texture shimmering from extreme minification without mipmaps.
        let step = 64u32;
        let needed = ((target_height + step - 1) / step) * step;
        let clamped_h = if needed >= src_h * 9 / 10 {
            src_h
        } else {
            needed.max(256).min(src_h)
        };

        if self.loaded_style_id.as_deref() == Some(style_id)
            && self.loaded_tex_height == clamped_h
            && self.hand_bind_group.is_some()
        {
            return;
        }

        let resized_buf;
        let (w, h, raw): (u32, u32, &[u8]) = if clamped_h < src_h {
            let new_w = ((src_w as f32 * clamped_h as f32 / src_h as f32).round() as u32).max(1);
            resized_buf = image::imageops::resize(
                &asset.rgba,
                new_w,
                clamped_h,
                image::imageops::FilterType::Lanczos3,
            );
            (new_w, clamped_h, resized_buf.as_raw())
        } else {
            (src_w, src_h, asset.rgba.as_raw())
        };

        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hand-texture"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            raw,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bg = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hand-texture-bg"),
            layout: &self.tex_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.hand_bind_group = Some(bg);
        self.loaded_style_id = Some(style_id.to_string());
        self.loaded_tex_height = clamped_h;
    }

    pub fn render(
        &mut self,
        gpu: &GpuContext,
        logical_w: f32,
        logical_h: f32,
        ink: &InkCanvas,
        typewriter: &TypewriterOverlay,
        hand: Option<(&HandPose, &HandAsset)>,
        laser: Option<&LaserPose>,
        pointer_hidden: bool,
    ) {
        gpu.queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::bytes_of(&Uniforms {
                screen_size: [logical_w.max(1.0), logical_h.max(1.0)],
                _pad: [0.0, 0.0],
            }),
        );

        let now = Instant::now();
        let mut color_verts: Vec<ColorVertex> = Vec::new();
        let mut glyph_verts: Vec<GlyphVertex> = Vec::new();
        tessellate_ink(&mut color_verts, ink, now);
        tessellate_typewriter(
            &mut color_verts,
            &mut glyph_verts,
            &mut self.glyph_atlas,
            gpu,
            typewriter,
            logical_w,
            logical_h,
            now,
        );
        if !pointer_hidden {
            if let Some(l) = laser {
                tessellate_laser(&mut color_verts, l);
            }
        }

        let mut tex_verts: Vec<TexVertex> = Vec::new();
        if !pointer_hidden {
            if let Some((pose, asset)) = hand {
                build_hand_quads(&mut tex_verts, pose, asset);
            }
        }

        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&gpu.device, &self.config);
                return;
            }
            Err(_) => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let color_buf = if !color_verts.is_empty() {
            Some(
                gpu.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("overlay-color-vb"),
                        contents: bytemuck::cast_slice(&color_verts),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
            )
        } else {
            None
        };

        let glyph_buf = if !glyph_verts.is_empty() {
            Some(
                gpu.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("overlay-glyph-vb"),
                        contents: bytemuck::cast_slice(&glyph_verts),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
            )
        } else {
            None
        };

        let tex_buf = if !tex_verts.is_empty() && self.hand_bind_group.is_some() {
            Some(
                gpu.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("overlay-tex-vb"),
                        contents: bytemuck::cast_slice(&tex_verts),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
            )
        } else {
            None
        };

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("overlay-encoder"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            if let Some(ref vb) = color_buf {
                pass.set_pipeline(&self.color_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.draw(0..color_verts.len() as u32, 0..1);
            }

            if let Some(ref vb) = glyph_buf {
                pass.set_pipeline(&self.glyph_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_bind_group(1, &self.glyph_atlas.bind_group, &[]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.draw(0..glyph_verts.len() as u32, 0..1);
            }

            if let (Some(ref vb), Some(ref bg)) = (&tex_buf, &self.hand_bind_group) {
                pass.set_pipeline(&self.tex_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_bind_group(1, bg, &[]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.draw(0..tex_verts.len() as u32, 0..1);
            }
        }

        gpu.queue.submit(Some(encoder.finish()));
        frame.present();
    }
}

fn build_hand_quads(out: &mut Vec<TexVertex>, pose: &HandPose, asset: &HandAsset) {
    let m = &asset.metrics;
    let rod_corners = pose.quad_corners(0.0, pose.rod_len);
    let hand_corners = pose.quad_corners(pose.rod_len, pose.rod_len + pose.hand_len);

    // Shadow pass first (offset in screen space).
    if pose.shadow_opacity > 0.001 {
        let shadow_params = [1.0, pose.shadow_opacity, pose.shadow_radius.min(28.0), 0.0];
        let offset = |pts: [(f32, f32); 4]| -> [(f32, f32); 4] {
            pts.map(|(x, y)| (x + pose.shadow_offset_x, y + pose.shadow_offset_y))
        };
        push_tex_quad(out, offset(rod_corners), m.wrist, m.rod_end, shadow_params);
        push_tex_quad(out, offset(hand_corners), m.hand_top, m.wrist, shadow_params);
    }

    // Main rod + hand pass.
    let normal_params = [0.0, 1.0, 0.0, 0.0];
    push_tex_quad(out, rod_corners, m.wrist, m.rod_end, normal_params);
    push_tex_quad(out, hand_corners, m.hand_top, m.wrist, normal_params);
}

fn push_tex_quad(
    out: &mut Vec<TexVertex>,
    corners: [(f32, f32); 4], // [tl, tr, br, bl]
    v_top: f32,
    v_bottom: f32,
    params: [f32; 4],
) {
    let tl = TexVertex { pos: [corners[0].0, corners[0].1], uv: [0.0, v_top], params };
    let tr = TexVertex { pos: [corners[1].0, corners[1].1], uv: [1.0, v_top], params };
    let br = TexVertex { pos: [corners[2].0, corners[2].1], uv: [1.0, v_bottom], params };
    let bl = TexVertex { pos: [corners[3].0, corners[3].1], uv: [0.0, v_bottom], params };
    out.extend_from_slice(&[tl, tr, br, tl, br, bl]);
}

fn tessellate_ink(out: &mut Vec<ColorVertex>, ink: &InkCanvas, now: Instant) {
    for stroke in &ink.strokes {
        let alpha = stroke.opacity(now);
        if alpha <= 0.005 || stroke.points.is_empty() {
            continue;
        }
        let smoothed = stroke.smoothed_points();
        let r = stroke.width * 0.5;

        // Subtle soft drop shadow underneath ink stroke.
        let shadow_col = [0.0, 0.0, 0.0, 0.18 * alpha];
        let shadow_pts: Vec<Point> = smoothed
            .iter()
            .map(|p| Point::new(p.x + 1.0, p.y + 1.5))
            .collect();
        tessellate_polyline(out, &shadow_pts, r, shadow_col, 1.8);

        let col = [
            stroke.color[0],
            stroke.color[1],
            stroke.color[2],
            stroke.color[3] * alpha,
        ];
        tessellate_polyline(out, &smoothed, r, col, 0.25);

        if let Some(wings) = stroke.arrowhead_segments() {
            for (a, b) in wings {
                let s_a = Point::new(a.x + 1.0, a.y + 1.5);
                let s_b = Point::new(b.x + 1.0, b.y + 1.5);
                tessellate_polyline(out, &[s_a, s_b], r, shadow_col, 1.8);
                tessellate_polyline(out, &[a, b], r, col, 0.25);
            }
        }
    }
}

fn tessellate_polyline(
    out: &mut Vec<ColorVertex>,
    pts: &[Point],
    radius: f32,
    color: [f32; 4],
    extra_feather: f32,
) {
    if pts.is_empty() {
        return;
    }
    // Filter out near-duplicate consecutive points so segment directions are always well-defined.
    let mut clean: Vec<Point> = Vec::with_capacity(pts.len());
    for &p in pts {
        if let Some(&last) = clean.last() {
            if last.dist(p) < 0.5 {
                continue;
            }
        }
        clean.push(p);
    }
    if clean.len() == 1 {
        push_disc(out, clean[0].x, clean[0].y, radius, color, 20, extra_feather);
        return;
    }

    let pad = 1.5 + extra_feather;
    let outer_r = radius + pad;
    let n = clean.len();
    let mut dirs: Vec<(f32, f32)> = Vec::with_capacity(n - 1);
    for w in clean.windows(2) {
        let dx = w[1].x - w[0].x;
        let dy = w[1].y - w[0].y;
        let len = dx.hypot(dy).max(1e-5);
        dirs.push((dx / len, dy / len));
    }

    // Build shared left/right ribbon edges with clamped miter joins so adjacent quads
    // never overlap (zero alpha overdraw during fade-out or translucent shadows).
    let mut left: Vec<[f32; 2]> = Vec::with_capacity(n);
    let mut right: Vec<[f32; 2]> = Vec::with_capacity(n);
    for i in 0..n {
        let p = clean[i];
        let (ox, oy) = if i == 0 {
            let (dx, dy) = dirs[0];
            (-dy * outer_r, dx * outer_r)
        } else if i == n - 1 {
            let (dx, dy) = dirs[n - 2];
            (-dy * outer_r, dx * outer_r)
        } else {
            let (dx0, dy0) = dirs[i - 1];
            let (dx1, dy1) = dirs[i];
            let (n0x, n0y) = (-dy0, dx0);
            let (n1x, n1y) = (-dy1, dx1);
            let bx = n0x + n1x;
            let by = n0y + n1y;
            let blen = bx.hypot(by);
            if blen < 1e-3 {
                (n1x * outer_r, n1y * outer_r)
            } else {
                let mx = bx / blen;
                let my = by / blen;
                let dot = (mx * n0x + my * n0y).max(0.55);
                let scale = (outer_r / dot).min(outer_r * 1.8);
                (mx * scale, my * scale)
            }
        };
        left.push([p.x + ox, p.y + oy]);
        right.push([p.x - ox, p.y - oy]);
    }

    let aa_left = [-outer_r, 0.0, radius, extra_feather];
    let aa_right = [outer_r, 0.0, radius, extra_feather];
    for i in 0..(n - 1) {
        let v0 = ColorVertex { pos: left[i], color, aa: aa_left };
        let v1 = ColorVertex { pos: right[i], color, aa: aa_right };
        let v2 = ColorVertex { pos: right[i + 1], color, aa: aa_right };
        let v3 = ColorVertex { pos: left[i + 1], color, aa: aa_left };
        out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
    }

    // Semicircular end caps that abut the ribbon edge without overlapping it.
    let (s_dx, s_dy) = dirs[0];
    let start_angle = (-s_dy).atan2(-s_dx);
    push_half_disc(
        out,
        clean[0].x,
        clean[0].y,
        radius,
        start_angle,
        color,
        12,
        extra_feather,
    );

    let (e_dx, e_dy) = dirs[n - 2];
    let end_angle = e_dy.atan2(e_dx);
    push_half_disc(
        out,
        clean[n - 1].x,
        clean[n - 1].y,
        radius,
        end_angle,
        color,
        12,
        extra_feather,
    );
}

fn push_half_disc(
    out: &mut Vec<ColorVertex>,
    cx: f32,
    cy: f32,
    radius: f32,
    center_angle: f32,
    color: [f32; 4],
    segments: usize,
    extra_feather: f32,
) {
    let outer_r = radius + 1.5 + extra_feather;
    let center = ColorVertex {
        pos: [cx, cy],
        color,
        aa: [0.0, 0.0, radius, extra_feather],
    };
    let start = center_angle - std::f32::consts::FRAC_PI_2;
    let span = std::f32::consts::PI;
    for i in 0..segments {
        let a0 = start + (i as f32 / segments as f32) * span;
        let a1 = start + ((i + 1) as f32 / segments as f32) * span;
        let (dx0, dy0) = (a0.cos() * outer_r, a0.sin() * outer_r);
        let (dx1, dy1) = (a1.cos() * outer_r, a1.sin() * outer_r);
        let v0 = ColorVertex {
            pos: [cx + dx0, cy + dy0],
            color,
            aa: [dx0, dy0, radius, extra_feather],
        };
        let v1 = ColorVertex {
            pos: [cx + dx1, cy + dy1],
            color,
            aa: [dx1, dy1, radius, extra_feather],
        };
        out.extend_from_slice(&[center, v0, v1]);
    }
}

fn tessellate_laser(out: &mut Vec<ColorVertex>, laser: &LaserPose) {
    // Soft radial glow ring (concentric alpha falloff).
    let steps = 5;
    for i in (1..=steps).rev() {
        let frac = i as f32 / steps as f32;
        let r = laser.radius + laser.glow_radius * frac;
        let a = 0.22 * (1.0 - frac).powi(2) + 0.04;
        push_disc(out, laser.x, laser.y, r, [1.0, 0.16, 0.12, a], 24, 2.0);
    }
    // Red laser body.
    push_disc(out, laser.x, laser.y, laser.radius, [1.0, 0.16, 0.12, 1.0], 24, 0.5);
    // Bright hot core.
    push_disc(
        out,
        laser.x,
        laser.y,
        laser.core_radius,
        [1.0, 0.86, 0.82, 0.95],
        20,
        0.5,
    );
}

fn push_disc(
    out: &mut Vec<ColorVertex>,
    cx: f32,
    cy: f32,
    radius: f32,
    color: [f32; 4],
    segments: usize,
    extra_feather: f32,
) {
    let outer_r = radius + 1.5 + extra_feather;
    let center = ColorVertex {
        pos: [cx, cy],
        color,
        aa: [0.0, 0.0, radius, extra_feather],
    };
    for i in 0..segments {
        let a0 = (i as f32 / segments as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segments as f32) * std::f32::consts::TAU;
        let (dx0, dy0) = (a0.cos() * outer_r, a0.sin() * outer_r);
        let (dx1, dy1) = (a1.cos() * outer_r, a1.sin() * outer_r);
        let v0 = ColorVertex {
            pos: [cx + dx0, cy + dy0],
            color,
            aa: [dx0, dy0, radius, extra_feather],
        };
        let v1 = ColorVertex {
            pos: [cx + dx1, cy + dy1],
            color,
            aa: [dx1, dy1, radius, extra_feather],
        };
        out.extend_from_slice(&[center, v0, v1]);
    }
}

/// Reusable egui + wgpu window surface for the floating toolbar and Settings windows.
pub struct EguiWindow {
    pub window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    pub ctx: egui::Context,
    pub state: egui_winit::State,
    renderer: egui_wgpu::Renderer,
    transparent: bool,
}

impl EguiWindow {
    pub fn new(gpu: &GpuContext, window: Arc<Window>, transparent: bool) -> Result<Self, String> {
        let size = window.inner_size();
        let surface = gpu
            .instance
            .create_surface(window.clone())
            .map_err(|e| format!("create_surface: {e}"))?;
        let config = gpu.surface_config(&surface, size.width, size.height, transparent, false);
        surface.configure(&gpu.device, &config);

        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let renderer = egui_wgpu::Renderer::new(&gpu.device, config.format, None, 1, false);
        Ok(Self {
            window,
            surface,
            config,
            ctx,
            state,
            renderer,
            transparent,
        })
    }

    pub fn resize(&mut self, gpu: &GpuContext, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        if self.config.width == width && self.config.height == height {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&gpu.device, &self.config);
    }

    pub fn on_window_event(&mut self, event: &winit::event::WindowEvent) -> bool {
        let resp = self.state.on_window_event(&self.window, event);
        if resp.repaint {
            self.window.request_redraw();
        }
        resp.consumed
    }

    pub fn render(&mut self, gpu: &GpuContext, mut run_ui: impl FnMut(&egui::Context)) {
        let raw_input = self.state.take_egui_input(&self.window);
        let full_output = self.ctx.run(raw_input, |ctx| run_ui(ctx));
        self.state
            .handle_platform_output(&self.window, full_output.platform_output);

        let tris = self
            .ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        for (id, delta) in &full_output.textures_delta.set {
            self.renderer
                .update_texture(&gpu.device, &gpu.queue, *id, delta);
        }

        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: full_output.pixels_per_point,
        };

        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&gpu.device, &self.config);
                return;
            }
            Err(_) => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("egui-encoder"),
            });

        self.renderer.update_buffers(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &tris,
            &screen_descriptor,
        );

        let clear = if self.transparent {
            wgpu::Color::TRANSPARENT
        } else {
            wgpu::Color {
                r: 0.11,
                g: 0.11,
                b: 0.13,
                a: 1.0,
            }
        };

        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let mut pass = pass.forget_lifetime();
            self.renderer.render(&mut pass, &tris, &screen_descriptor);
        }

        gpu.queue.submit(Some(encoder.finish()));
        frame.present();

        for id in &full_output.textures_delta.free {
            self.renderer.free_texture(id);
        }
    }
}


fn tessellate_typewriter(
    color_out: &mut Vec<ColorVertex>,
    glyph_out: &mut Vec<GlyphVertex>,
    atlas: &mut GlyphAtlas,
    gpu: &GpuContext,
    typewriter: &TypewriterOverlay,
    screen_w: f32,
    screen_h: f32,
    now: Instant,
) {
    for strip in typewriter.strips() {
        tessellate_strip(
            color_out, glyph_out, atlas, gpu, strip, screen_w, screen_h, now,
        );
    }
}

fn rotate_pt(px: f32, py: f32, cx: f32, cy: f32, sin_r: f32, cos_r: f32) -> [f32; 2] {
    let dx = px - cx;
    let dy = py - cy;
    [cx + dx * cos_r - dy * sin_r, cy + dx * sin_r + dy * cos_r]
}

fn tessellate_strip(
    color_out: &mut Vec<ColorVertex>,
    glyph_out: &mut Vec<GlyphVertex>,
    atlas: &mut GlyphAtlas,
    gpu: &GpuContext,
    strip: &TypeStrip,
    screen_w: f32,
    screen_h: f32,
    now: Instant,
) {
    let (base_x, base_y, w, h) = strip.layout_rect(screen_w, screen_h);
    let (dx, dy, strip_rot, strip_alpha) = strip.strip_transform(now);
    if strip_alpha <= 0.005 {
        return;
    }

    let x = base_x + dx;
    let y = base_y + dy;
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let (sin_s, cos_s) = strip_rot.sin_cos();
    let xform = |px: f32, py: f32| rotate_pt(px, py, cx, cy, sin_s, cos_s);

    let accent = if strip.phase == StripPhase::Pinned {
        [0.98, 0.78, 0.28, 1.0]
    } else {
        strip.accent_color
    };

    // 1. Deep multi-layer soft drop shadow for bold floating presence.
    push_rounded_rect_xform(
        color_out,
        x - 8.0,
        y + 8.0,
        w + 16.0,
        h + 16.0,
        22.0,
        [0.0, 0.0, 0.0, 0.14 * strip_alpha],
        &xform,
    );
    push_rounded_rect_xform(
        color_out,
        x - 4.0,
        y + 5.0,
        w + 8.0,
        h + 8.0,
        19.0,
        [0.0, 0.0, 0.0, 0.22 * strip_alpha],
        &xform,
    );
    push_rounded_rect_xform(
        color_out,
        x - 1.5,
        y + 3.0,
        w + 3.0,
        h + 3.0,
        17.5,
        [0.0, 0.0, 0.0, 0.28 * strip_alpha],
        &xform,
    );

    // 2. Crisp outer hairline border + dark-glass typewriter ribbon body.
    push_rounded_rect_xform(
        color_out,
        x - 1.6,
        y - 1.6,
        w + 3.2,
        h + 3.2,
        17.5,
        [1.0, 0.98, 0.94, 0.20 * strip_alpha],
        &xform,
    );
    push_rounded_rect_xform(
        color_out,
        x,
        y,
        w,
        h,
        16.0,
        [0.075, 0.075, 0.105, 0.93 * strip_alpha],
        &xform,
    );

    // 3. Subtle top sheen line for tactile depth.
    push_quad_xform(
        color_out,
        x + 16.0,
        y + 1.2,
        (w - 32.0).max(0.0),
        1.5,
        [1.0, 1.0, 1.0, 0.10 * strip_alpha],
        &xform,
    );

    // 4. Left-edge bold mechanical accent bar (ink color, or gold when pinned).
    push_rounded_rect_xform(
        color_out,
        x + 10.0,
        y + 14.0,
        5.0,
        (h - 28.0).max(10.0),
        2.5,
        [accent[0], accent[1], accent[2], 0.95 * strip_alpha],
        &xform,
    );

    // 5. Bottom countdown fuse bar during Holding phase.
    if strip.phase == StripPhase::Holding {
        let rem = strip.hold_remaining(now);
        let fuse_w = ((w - 32.0) * rem).max(0.0);
        if fuse_w > 1.0 {
            push_rounded_rect_xform(
                color_out,
                x + 16.0,
                y + h - 4.5,
                fuse_w,
                3.0,
                1.5,
                [accent[0], accent[1], accent[2], 0.72 * strip_alpha],
                &xform,
            );
        }
    }

    // 6. Per-glyph impact shockwaves, flash halos & stamped characters.
    let baseline_y = y + STRIP_PAD_Y + atlas.ascent_logical + 2.0;
    let text_start_x = x + STRIP_PAD_X;

    for (idx, g) in strip.glyphs.iter().enumerate() {
        let (gx_off, gy_off, g_scale, g_rot, flash, shock_u, g_alpha) =
            strip.glyph_transform(idx, now);
        let total_alpha = g_alpha * strip_alpha;
        if total_alpha <= 0.005 {
            continue;
        }

        let cell_cx = text_start_x + (idx as f32 + 0.5) * CELL_ADVANCE_PX + gx_off;
        let cell_cy = y + STRIP_PAD_Y + FONT_SIZE_PX * 0.5 + gy_off;

        // Expanding mechanical shockwave ring + impact flash halo on freshly struck glyph!
        if shock_u < 0.99 && !g.ch.is_whitespace() {
            let p = xform(cell_cx, cell_cy);
            let ring_r = 12.0 + shock_u * 30.0;
            let ring_a = (1.0 - shock_u).powi(2) * 0.45 * strip_alpha;
            push_ring(
                color_out,
                p[0],
                p[1],
                ring_r,
                2.4 * (1.0 - shock_u * 0.5),
                [accent[0], accent[1], accent[2], ring_a],
                20,
            );
        }
        if flash > 0.01 && !g.ch.is_whitespace() {
            let p = xform(cell_cx, cell_cy);
            let r = 18.0 + (1.0 - flash) * 20.0;
            push_disc(
                color_out,
                p[0],
                p[1],
                r,
                [accent[0], accent[1], accent[2], flash * 0.36 * strip_alpha],
                16,
                2.0,
            );
            push_disc(
                color_out,
                p[0],
                p[1],
                r * 0.48,
                [1.0, 0.98, 0.92, flash * 0.48 * strip_alpha],
                12,
                1.2,
            );
        }

        let cached = atlas.get_or_rasterize(gpu, g.ch);
        if cached.empty {
            continue;
        }

        // Center each glyph cleanly inside its monospace cell.
        let center_adjust = (CELL_ADVANCE_PX - cached.advance) * 0.5;
        let pen_x = text_start_x + idx as f32 * CELL_ADVANCE_PX + center_adjust + gx_off;
        let pen_y = baseline_y + gy_off;
        let left = pen_x + cached.min_x;
        let top = pen_y + cached.min_y;
        let right = left + cached.w;
        let bottom = top + cached.h;

        let gcx = (left + right) * 0.5;
        let gcy = (top + bottom) * 0.5;
        let (sin_g, cos_g) = g_rot.sin_cos();

        let map_corner = |px: f32, py: f32, shadow_dx: f32, shadow_dy: f32| -> [f32; 2] {
            let lx = (px - gcx) * g_scale;
            let ly = (py - gcy) * g_scale;
            let rx = gcx + lx * cos_g - ly * sin_g + shadow_dx;
            let ry = gcy + lx * sin_g + ly * cos_g + shadow_dy;
            xform(rx, ry)
        };

        // Bold crisp glyph drop shadow.
        let s_col = [0.0, 0.0, 0.0, 0.50 * total_alpha];
        push_glyph_quad(
            glyph_out,
            [
                map_corner(left, top, 1.5, 2.6),
                map_corner(right, top, 1.5, 2.6),
                map_corner(right, bottom, 1.5, 2.6),
                map_corner(left, bottom, 1.5, 2.6),
            ],
            cached,
            s_col,
        );

        // Warm paper-white ink that flares bright white on mechanical strike!
        let mix = (flash * 0.72).clamp(0.0, 1.0);
        let ink_col = [
            0.97 + (1.0 - 0.97) * mix,
            0.95 + (0.98 - 0.95) * mix,
            0.90 + (1.0 - 0.90) * mix,
            total_alpha,
        ];
        push_glyph_quad(
            glyph_out,
            [
                map_corner(left, top, 0.0, 0.0),
                map_corner(right, top, 0.0, 0.0),
                map_corner(right, bottom, 0.0, 0.0),
                map_corner(left, bottom, 0.0, 0.0),
            ],
            cached,
            ink_col,
        );
    }

    // 7. Micro ink-dust sparks radiating from freshly struck keys.
    for sp in &strip.sparks {
        let age = now.duration_since(sp.born_at).as_secs_f32();
        let u = (age / sp.lifetime).clamp(0.0, 1.0);
        let a = (1.0 - u) * (1.0 - u) * sp.color[3] * strip_alpha;
        if a > 0.01 {
            let p = xform(x + sp.x, y + sp.y);
            push_disc(
                color_out,
                p[0],
                p[1],
                sp.size * (1.0 - 0.45 * u),
                [sp.color[0], sp.color[1], sp.color[2], a],
                8,
                0.6,
            );
        }
    }

    // 8. Chunky mechanical hammer caret while actively typing.
    if strip.phase == StripPhase::Typing {
        let since_flash = now.duration_since(strip.caret_flash_at).as_secs_f32();
        let blink = if since_flash < 0.35 {
            1.0
        } else {
            0.42 + 0.58 * ((since_flash * 5.2).cos() * 0.5 + 0.5)
        };
        let cx_pos = text_start_x + strip.caret_x + 4.0;
        let cy_pos = y + STRIP_PAD_Y + 2.0;
        let ch_h = FONT_SIZE_PX - 4.0;
        push_rounded_rect_xform(
            color_out,
            cx_pos,
            cy_pos,
            4.5,
            ch_h,
            2.0,
            [accent[0], accent[1], accent[2], blink * strip_alpha],
            &xform,
        );
    }
}

fn push_ring(
    out: &mut Vec<ColorVertex>,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    color: [f32; 4],
    segs: usize,
) {
    let r_in = (radius - thickness * 0.5).max(0.0);
    let r_out = radius + thickness * 0.5;
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let aa = [0.0; 4];
        let p0_in = ColorVertex { pos: [cx + c0 * r_in, cy + s0 * r_in], color, aa };
        let p0_out = ColorVertex { pos: [cx + c0 * r_out, cy + s0 * r_out], color, aa };
        let p1_out = ColorVertex { pos: [cx + c1 * r_out, cy + s1 * r_out], color, aa };
        let p1_in = ColorVertex { pos: [cx + c1 * r_in, cy + s1 * r_in], color, aa };
        out.extend_from_slice(&[p0_in, p0_out, p1_out, p0_in, p1_out, p1_in]);
    }
}

fn push_glyph_quad(
    out: &mut Vec<GlyphVertex>,
    corners: [[f32; 2]; 4],
    g: CachedGlyph,
    color: [f32; 4],
) {
    let tl = GlyphVertex {
        pos: corners[0],
        uv: [g.u0, g.v0],
        color,
    };
    let tr = GlyphVertex {
        pos: corners[1],
        uv: [g.u1, g.v0],
        color,
    };
    let br = GlyphVertex {
        pos: corners[2],
        uv: [g.u1, g.v1],
        color,
    };
    let bl = GlyphVertex {
        pos: corners[3],
        uv: [g.u0, g.v1],
        color,
    };
    out.extend_from_slice(&[tl, tr, br, tl, br, bl]);
}

fn push_quad_xform(
    out: &mut Vec<ColorVertex>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: [f32; 4],
    xform: &impl Fn(f32, f32) -> [f32; 2],
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let aa = [0.0; 4];
    let tl = ColorVertex { pos: xform(x, y), color, aa };
    let tr = ColorVertex { pos: xform(x + w, y), color, aa };
    let br = ColorVertex { pos: xform(x + w, y + h), color, aa };
    let bl = ColorVertex { pos: xform(x, y + h), color, aa };
    out.extend_from_slice(&[tl, tr, br, tl, br, bl]);
}

fn push_rounded_rect_xform(
    out: &mut Vec<ColorVertex>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    color: [f32; 4],
    xform: &impl Fn(f32, f32) -> [f32; 2],
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let r = radius.min(w * 0.5).min(h * 0.5);
    let segs = 6;
    let corners = [
        (x + w - r, y + r, -std::f32::consts::FRAC_PI_2, 0.0),
        (x + w - r, y + h - r, 0.0, std::f32::consts::FRAC_PI_2),
        (
            x + r,
            y + h - r,
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ),
        (
            x + r,
            y + r,
            std::f32::consts::PI,
            std::f32::consts::PI * 1.5,
        ),
    ];

    let mut ring: Vec<[f32; 2]> = Vec::with_capacity(4 * (segs + 1));
    for (cx, cy, a0, a1) in corners {
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let a = a0 + (a1 - a0) * t;
            ring.push(xform(cx + a.cos() * r, cy + a.sin() * r));
        }
    }

    let aa = [0.0; 4];
    let center = ColorVertex {
        pos: xform(x + w * 0.5, y + h * 0.5),
        color,
        aa,
    };
    for i in 0..ring.len() {
        let p0 = ring[i];
        let p1 = ring[(i + 1) % ring.len()];
        out.push(center);
        out.push(ColorVertex { pos: p0, color, aa });
        out.push(ColorVertex { pos: p1, color, aa });
    }
}
