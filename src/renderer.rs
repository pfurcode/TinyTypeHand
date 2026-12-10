use crate::arm_physics::{HandPose, LaserPose};
use crate::ink::{InkCanvas, InkStroke, Point, TapRipple};
use crate::pointer_style::HandAsset;
use crate::spotlight::{FocusStop, SpotlightShape};
use crate::typewriter::{
    char_cell_width, StripPhase, TypeStrip, TypewriterOverlay, CELL_ADVANCE_PX, FONT_SIZE_PX,
};
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;
use wgpu::util::DeviceExt;
use winit::window::Window;

const OVERLAY_WGSL: &str = r#"
struct Uniforms {
    screen_size: vec2<f32>,
    spotlight_center: vec2<f32>,
    spotlight_params: vec4<f32>, // x: radius_px, y: feather_px, z: dim_opacity, w: shape_mode (0=circle, 1=slit, 2=rect)
    surface_params: vec4<f32>,   // x: is_srgb (0 or 1), y: scale_factor, z: rim_opacity, w: pinned (0 or 1)
    spotlight_extra: vec4<f32>,  // x: half_w_px, y: half_h_px, z: corner_r_px, w: reserved
};

@group(0) @binding(0)
var<uniform> u: Uniforms;

fn srgb_to_linear_ch(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if (x <= 0.04045) {
        return x / 12.92;
    }
    return pow((x + 0.055) / 1.055, 2.4);
}

fn srgb_to_linear(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        srgb_to_linear_ch(rgb.r),
        srgb_to_linear_ch(rgb.g),
        srgb_to_linear_ch(rgb.b),
    );
}

fn linear_to_srgb_ch(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if (x <= 0.0031308) {
        return x * 12.92;
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

fn linear_to_srgb(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        linear_to_srgb_ch(rgb.r),
        linear_to_srgb_ch(rgb.g),
        linear_to_srgb_ch(rgb.b),
    );
}

struct ColorVertexIn {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) aa: vec4<f32>,  // xy: local offset in px, z: radius or half_w (px), w: extra feather (px)
    @location(3) sdf: vec4<f32>, // x: mode (0=off, 1=disc/line, 2=ring, 3=rounded_rect, 4=dashed_ring),
                                 // y: half_h (rect) | half_thickness (ring/dash),
                                 // z: corner_r (rect) | dashes (dash),
                                 // w: duty_cycle (dash)
};

struct ColorVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) aa: vec4<f32>,
    @location(2) sdf: vec4<f32>,
};

@vertex
fn vs_color(in: ColorVertexIn) -> ColorVertexOut {
    let screen = max(u.screen_size, vec2<f32>(1.0));
    let ndc_x = (in.pos.x / screen.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / screen.y) * 2.0;
    var out: ColorVertexOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.color = in.color;
    out.aa = in.aa;
    out.sdf = in.sdf;
    return out;
}

@fragment
fn fs_color(in: ColorVertexOut) -> @location(0) vec4<f32> {
    var a = clamp(in.color.a, 0.0, 1.0);
    let mode = i32(in.sdf.x + 0.5);
    let p = in.aa.xy;
    var sd = 0.0;
    if (mode == 1) {
        // Disc / Polyline / Half-disc: aa.z = radius
        sd = length(p) - max(in.aa.z, 0.0);
    } else if (mode == 2) {
        // Ring: aa.z = mid_radius, sdf.y = half_thickness
        sd = abs(length(p) - max(in.aa.z, 0.0)) - max(in.sdf.y, 0.0);
    } else if (mode == 3) {
        // Rounded rect (or quad when corner_r == 0): aa.z = half_w, sdf.y = half_h, sdf.z = corner_r
        let b = max(vec2<f32>(in.aa.z, in.sdf.y), vec2<f32>(0.0));
        let r = clamp(in.sdf.z, 0.0, min(b.x, b.y));
        let q = abs(p) - (b - vec2<f32>(r));
        sd = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
    } else if (mode == 4) {
        // Dashed ring with crisp radial + angular AA
        let r_len = length(p);
        let d_rad = abs(r_len - max(in.aa.z, 0.0)) - max(in.sdf.y, 0.0);
        let period = 6.28318530718 / max(in.sdf.z, 1.0);
        // Avoid undefined atan2(0.0, 0.0) NaN propagation into screen-space derivatives.
        let safe_p = select(p, vec2<f32>(1.0, 0.0), r_len < 1e-4);
        let ang = atan2(safe_p.y, safe_p.x) + 3.14159265359;
        let cell = ((ang % period) + period) % period - period * 0.5;
        let half_dash = period * clamp(in.sdf.w, 0.0, 1.0) * 0.5;
        let d_ang = (abs(cell) - half_dash) * max(r_len, 1.0);
        sd = max(d_rad, d_ang);
    }
    // Compute derivatives unconditionally in uniform control flow for naga validation.
    // For mode 4 (dashed ring), use continuous `p.x` derivatives so the atan2 / modulo dash seams
    // never cause 2x2 quad derivative spikes.
    let sd_px_w = max(length(vec2<f32>(dpdx(sd), dpdy(sd))), 1e-4);
    let ring_px_w = max(length(vec2<f32>(dpdx(p.x), dpdy(p.x))), 1.0 / max(u.surface_params.y, 1.0));
    let px_w = select(sd_px_w, ring_px_w, mode == 4);
    if (mode > 0) {
        let half_w = max(0.5 * px_w + max(in.aa.w, 0.0), 1e-4);
        let cov = 1.0 - smoothstep(-half_w, half_w, sd);
        a = a * cov;
    }
    // Convert sRGB vertex colors into linear space on *Srgb targets before premultiplying.
    let base_rgb = clamp(in.color.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let rgb = select(base_rgb, srgb_to_linear(base_rgb), u.surface_params.x > 0.5);
    return vec4<f32>(rgb * a, a);
}

struct TexVertexIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) params: vec4<f32>, // x: is_shadow, y: shadow_opacity, z: blur_logical_px, w: v_max_clip (0=1.0)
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
    let screen = max(u.screen_size, vec2<f32>(1.0));
    let ndc_x = (in.pos.x / screen.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / screen.y) * 2.0;
    var out: TexVertexOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = in.uv;
    out.params = in.params;
    return out;
}

fn sample_alpha_clamped(uv: vec2<f32>, lod: f32, v_max: f32) -> f32 {
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > v_max) {
        return 0.0;
    }
    return textureSampleLevel(hand_tex, hand_sampler, uv, lod).a;
}

@fragment
fn fs_tex(in: TexVertexOut) -> @location(0) vec4<f32> {
    // Evaluate derivatives and implicit-LOD sample in uniform control flow.
    let uv_per_px = vec2<f32>(
        length(vec2<f32>(dpdx(in.uv.x), dpdy(in.uv.x))),
        length(vec2<f32>(dpdx(in.uv.y), dpdy(in.uv.y))),
    );
    let main_c = textureSampleBias(hand_tex, hand_sampler, in.uv, -0.35);

    if (in.params.x > 0.5) {
        // Screen-space isotropic 13-tap dual-ring Gaussian disk with mip-assisted pre-filtering.
        // Scale logical blur radius into physical pixels so HiDPI/Retina matches 1x displays.
        let blur_phys = max(in.params.z, 0.0) * max(u.surface_params.y, 1.0);
        let blur_uv = uv_per_px * blur_phys;
        let lod = log2(max(blur_phys * 0.35, 1.0));
        let v_max = select(1.0, in.params.w, in.params.w > 0.0);

        var a = sample_alpha_clamped(in.uv, lod, v_max) * 0.16;
        let r1 = blur_uv * 0.45;
        a += sample_alpha_clamped(in.uv + vec2<f32>( r1.x,  r1.y), lod, v_max) * 0.10;
        a += sample_alpha_clamped(in.uv + vec2<f32>(-r1.x,  r1.y), lod, v_max) * 0.10;
        a += sample_alpha_clamped(in.uv + vec2<f32>( r1.x, -r1.y), lod, v_max) * 0.10;
        a += sample_alpha_clamped(in.uv + vec2<f32>(-r1.x, -r1.y), lod, v_max) * 0.10;

        let r2 = blur_uv;
        let d2 = blur_uv * 0.70710678;
        a += sample_alpha_clamped(in.uv + vec2<f32>( r2.x,  0.0), lod, v_max) * 0.055;
        a += sample_alpha_clamped(in.uv + vec2<f32>(-r2.x,  0.0), lod, v_max) * 0.055;
        a += sample_alpha_clamped(in.uv + vec2<f32>( 0.0,  r2.y), lod, v_max) * 0.055;
        a += sample_alpha_clamped(in.uv + vec2<f32>( 0.0, -r2.y), lod, v_max) * 0.055;
        a += sample_alpha_clamped(in.uv + vec2<f32>( d2.x,  d2.y), lod, v_max) * 0.055;
        a += sample_alpha_clamped(in.uv + vec2<f32>(-d2.x,  d2.y), lod, v_max) * 0.055;
        a += sample_alpha_clamped(in.uv + vec2<f32>( d2.x, -d2.y), lod, v_max) * 0.055;
        a += sample_alpha_clamped(in.uv + vec2<f32>(-d2.x, -d2.y), lod, v_max) * 0.055;

        let out_a = clamp(a * clamp(in.params.y, 0.0, 1.0), 0.0, 1.0);
        return vec4<f32>(0.0, 0.0, 0.0, out_a);
    }
    // Hand texture is uploaded premultiplied in linear space via Rgba8UnormSrgb.
    // Clamp premultiplied RGB to [0, a] so 8-bit sRGB mip quantization never creates bright fringes.
    let clamped_a = clamp(main_c.a, 0.0, 1.0);
    let clamped_rgb = clamp(main_c.rgb, vec3<f32>(0.0), vec3<f32>(clamped_a));
    if (u.surface_params.x > 0.5 || clamped_a <= 1e-4) {
        return vec4<f32>(clamped_rgb, clamped_a);
    }
    let straight = clamp(clamped_rgb / clamped_a, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(linear_to_srgb(straight) * clamped_a, clamped_a);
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
    let screen = max(u.screen_size, vec2<f32>(1.0));
    let ndc_x = (in.pos.x / screen.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / screen.y) * 2.0;
    var out: GlyphVertexOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

@fragment
fn fs_glyph(in: GlyphVertexOut) -> @location(0) vec4<f32> {
    let cov = textureSample(hand_tex, hand_sampler, in.uv).r;
    let a = cov * clamp(in.color.a, 0.0, 1.0);
    let base_rgb = clamp(in.color.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let rgb = select(base_rgb, srgb_to_linear(base_rgb), u.surface_params.x > 0.5);
    return vec4<f32>(rgb * a, a);
}

struct SpotlightVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) screen_pos: vec2<f32>,
};

@vertex
fn vs_spotlight(@builtin(vertex_index) vid: u32) -> SpotlightVertexOut {
    var ndc = vec2<f32>(-1.0, 1.0);
    if (vid == 1u) {
        ndc = vec2<f32>(3.0, 1.0);
    } else if (vid == 2u) {
        ndc = vec2<f32>(-1.0, -3.0);
    }
    var out: SpotlightVertexOut;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.screen_pos = vec2<f32>(
        (ndc.x + 1.0) * 0.5 * u.screen_size.x,
        (1.0 - ndc.y) * 0.5 * u.screen_size.y,
    );
    return out;
}

@fragment
fn fs_spotlight(in: SpotlightVertexOut) -> @location(0) vec4<f32> {
    let p = in.screen_pos - u.spotlight_center;
    let mode = i32(u.spotlight_params.w + 0.5);
    let radius = max(u.spotlight_params.x, 1.0);
    let feather = max(u.spotlight_params.y, 1.0);
    var sd = 0.0;
    if (mode == 1) {
        // Horizontal reading slit spanning the display width.
        let half_h = max(radius * 0.44, 22.0);
        sd = abs(p.y) - half_h;
    } else if (mode == 2) {
        // Rounded rectangular stage cutout window.
        let half_sz = max(u.spotlight_extra.xy, vec2<f32>(20.0));
        let cr = min(max(u.spotlight_extra.z, 4.0), min(half_sz.x, half_sz.y));
        let q = abs(p) - (half_sz - vec2<f32>(cr));
        sd = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - cr;
    } else {
        // Classic circular spotlight beam.
        sd = length(p) - radius;
    }

    let mask = smoothstep(0.0, feather, sd);
    // Apply interleaved gradient noise dither (±0.5 LSB) strictly inside the feather transition
    // band so the lit center stays crystal-clear (a == 0) and outer dim stays uniform.
    let ign = fract(52.9829189 * fract(dot(in.clip_pos.xy, vec2<f32>(0.06711056, 0.00583715))));
    let dither = select(0.0, (ign - 0.5) / 255.0, mask > 0.0 && mask < 1.0);
    let dim_a = clamp(mask * clamp(u.spotlight_params.z, 0.0, 1.0) + dither, 0.0, 1.0);

    // Subtle crisp rim glow along the lit edge (sky-cyan free, warm amber-gold when pinned).
    let rim_band = (1.0 - smoothstep(0.0, 2.2, abs(sd))) * clamp(u.surface_params.z, 0.0, 1.0);
    let rim_srgb = select(vec3<f32>(0.38, 0.78, 1.0), vec3<f32>(0.98, 0.78, 0.28), u.surface_params.w > 0.5);
    let rim_rgb = select(rim_srgb, srgb_to_linear(rim_srgb), u.surface_params.x > 0.5);

    let out_a = clamp(dim_a + rim_band * (1.0 - dim_a), 0.0, 1.0);
    return vec4<f32>(rim_rgb * rim_band, out_a);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    screen_size: [f32; 2],
    spotlight_center: [f32; 2],
    spotlight_params: [f32; 4],
    surface_params: [f32; 4],
    spotlight_extra: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresentationVisuals {
    pub spotlight_enabled: bool,
    pub spotlight_shape: SpotlightShape,
    pub spotlight_radius: f32,
    pub spotlight_half_size: [f32; 2],
    pub spotlight_feather: f32,
    pub spotlight_dim_opacity: f32,
    pub spotlight_rim_opacity: f32,
    pub spotlight_pinned: bool,
    pub spotlight_center: [f32; 2],
    pub eraser_active: bool,
    pub eraser_radius: f32,
    pub eraser_pos: [f32; 2],
    pub hovered_stroke_index: Option<usize>,
    pub hold_indicator_active: bool,
}

impl Default for PresentationVisuals {
    fn default() -> Self {
        Self {
            spotlight_enabled: false,
            spotlight_shape: SpotlightShape::Circle,
            spotlight_radius: 180.0,
            spotlight_half_size: [240.0, 140.0],
            spotlight_feather: 40.0,
            spotlight_dim_opacity: 0.55,
            spotlight_rim_opacity: 0.24,
            spotlight_pinned: false,
            spotlight_center: [0.0, 0.0],
            eraser_active: false,
            eraser_radius: 22.0,
            eraser_pos: [0.0, 0.0],
            hovered_stroke_index: None,
            hold_indicator_active: false,
        }
    }
}

const OVERLAY_MSAA_SAMPLES: u32 = 4;
const HAND_TEX_PAD: u32 = 2;
const MAX_CACHED_HAND_TEXTURES: usize = 8;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ColorVertex {
    pos: [f32; 2],
    color: [f32; 4],
    aa: [f32; 4],
    sdf: [f32; 4],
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
const HINT_FONT_SIZE_PX: f32 = 12.0;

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
    atlas_size: u32,
    cache: HashMap<(char, u16), CachedGlyph>,
    scratch_pixels: Vec<u8>,
    cursor_x: u32,
    cursor_y: u32,
    row_h: u32,
    generation: u64,
    scale_factor: f32,
    ascent_logical: f32,
    hint_ascent_logical: f32,
}

impl GlyphAtlas {
    fn new(
        gpu: &GpuContext,
        tex_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        scale_factor: f32,
    ) -> Self {
        let sf = if scale_factor.is_finite() {
            scale_factor.clamp(1.0, 4.0)
        } else {
            1.0
        };
        let atlas_size = ATLAS_SIZE.min(gpu.device.limits().max_texture_dimension_2d.max(256));
        let font = load_typewriter_font();
        let ascent_logical = font.as_scaled(PxScale::from(FONT_SIZE_PX * sf)).ascent() / sf;
        let hint_ascent_logical =
            font.as_scaled(PxScale::from(HINT_FONT_SIZE_PX * sf)).ascent() / sf;

        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("typewriter-glyph-atlas"),
            size: wgpu::Extent3d {
                width: atlas_size,
                height: atlas_size,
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

        let mut atlas = Self {
            font,
            texture,
            bind_group,
            atlas_size,
            cache: HashMap::new(),
            scratch_pixels: Vec::new(),
            cursor_x: 0,
            cursor_y: 0,
            row_h: 0,
            generation: 0,
            scale_factor: sf,
            ascent_logical,
            hint_ascent_logical,
        };
        atlas.prewarm_ascii(gpu);
        atlas
    }

    fn generation(&self) -> u64 {
        self.generation
    }

    fn ascent_for(&self, logical_px: f32) -> f32 {
        let px = if logical_px.is_finite() {
            logical_px.clamp(8.0, 160.0)
        } else {
            FONT_SIZE_PX
        };
        self.font
            .as_scaled(PxScale::from(px * self.scale_factor))
            .ascent()
            / self.scale_factor
    }

    fn set_scale_factor(&mut self, gpu: &GpuContext, scale_factor: f32) {
        let sf = if scale_factor.is_finite() {
            scale_factor.clamp(1.0, 4.0)
        } else {
            1.0
        };
        if (sf - self.scale_factor).abs() < 0.05 {
            return;
        }
        self.scale_factor = sf;
        self.ascent_logical = self.font.as_scaled(PxScale::from(FONT_SIZE_PX * sf)).ascent() / sf;
        self.hint_ascent_logical = self
            .font
            .as_scaled(PxScale::from(HINT_FONT_SIZE_PX * sf))
            .ascent()
            / sf;
        self.cache.clear();
        self.cursor_x = 0;
        self.cursor_y = 0;
        self.row_h = 0;
        self.generation = self.generation.wrapping_add(1);
        self.prewarm_ascii(gpu);
    }

    fn prewarm_ascii(&mut self, gpu: &GpuContext) {
        for b in 32u8..=126u8 {
            let _ = self.get_or_rasterize(gpu, b as char, FONT_SIZE_PX);
        }
    }

    fn get_or_rasterize(&mut self, gpu: &GpuContext, ch: char, logical_px: f32) -> CachedGlyph {
        let logical_px = if logical_px.is_finite() {
            logical_px.clamp(1.0, 200.0)
        } else {
            FONT_SIZE_PX
        };
        let size_key = (logical_px * 10.0).round().clamp(10.0, 2000.0) as u16;
        if let Some(&cached) = self.cache.get(&(ch, size_key)) {
            return cached;
        }

        let sf = self.scale_factor;
        let raster_px = logical_px * sf;
        let inv_sf = 1.0 / sf;
        let gid = self.font.glyph_id(ch);
        let scaled = self.font.as_scaled(PxScale::from(raster_px));
        let advance = scaled.h_advance(gid) * inv_sf;
        let empty_glyph = CachedGlyph {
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
        let glyph = gid.with_scale_and_position(
            PxScale::from(raster_px),
            ab_glyph::point(0.0, 0.0),
        );

        let Some(outlined) = self.font.outline_glyph(glyph) else {
            self.cache.insert((ch, size_key), empty_glyph);
            return empty_glyph;
        };

        let bb = outlined.px_bounds();
        let gw = (bb.width().ceil() as u32).max(1);
        let gh = (bb.height().ceil() as u32).max(1);
        // Upload a 1px transparent border around every glyph so linear filtering never
        // bleeds neighboring glyphs or stale texels after scale changes / atlas wrap.
        let pw = gw + 2;
        let ph = gh + 2;
        let atlas_size = self.atlas_size;
        if pw > atlas_size || ph > atlas_size {
            self.cache.insert((ch, size_key), empty_glyph);
            return empty_glyph;
        }

        if self.cursor_x + pw > atlas_size {
            self.cursor_x = 0;
            self.cursor_y += self.row_h;
            self.row_h = 0;
        }
        if self.cursor_y + ph > atlas_size {
            // Atlas full; clear cache, bump generation, and reuse from top.
            self.cache.clear();
            self.cursor_x = 0;
            self.cursor_y = 0;
            self.row_h = 0;
            self.generation = self.generation.wrapping_add(1);
        }

        let total = (pw * ph) as usize;
        self.scratch_pixels.clear();
        self.scratch_pixels.resize(total, 0u8);
        outlined.draw(|x, y, cov| {
            if x < gw && y < gh {
                let idx = ((y + 1) * pw + (x + 1)) as usize;
                // Linear coverage blends cleanly into the *Srgb render target without edge bloat.
                let c = cov.clamp(0.0, 1.0);
                self.scratch_pixels[idx] = (c * 255.0).round() as u8;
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
            &self.scratch_pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pw),
                rows_per_image: Some(ph),
            },
            wgpu::Extent3d {
                width: pw,
                height: ph,
                depth_or_array_layers: 1,
            },
        );

        let inv = 1.0 / atlas_size as f32;
        let gx = self.cursor_x + 1;
        let gy = self.cursor_y + 1;
        let entry = CachedGlyph {
            u0: gx as f32 * inv,
            v0: gy as f32 * inv,
            u1: (gx + gw) as f32 * inv,
            v1: (gy + gh) as f32 * inv,
            min_x: bb.min.x * inv_sf,
            min_y: bb.min.y * inv_sf,
            w: gw as f32 * inv_sf,
            h: gh as f32 * inv_sf,
            advance,
            empty: false,
        };

        self.cursor_x += pw;
        self.row_h = self.row_h.max(ph);
        self.cache.insert((ch, size_key), entry);
        entry
    }
}

pub(crate) fn load_typewriter_font() -> FontVec {
    #[cfg(target_os = "windows")]
    {
        let win_root = std::env::var_os("WINDIR")
            .or_else(|| std::env::var_os("SystemRoot"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("C:\\Windows"));
        let fonts_dir = win_root.join("Fonts");
        for name in [
            "courbd.ttf",
            "consolab.ttf",
            "CascadiaMono.ttf",
            "cour.ttf",
            "consola.ttf",
        ] {
            if let Ok(bytes) = std::fs::read(fonts_dir.join(name)) {
                if let Ok(font) = FontVec::try_from_vec(bytes) {
                    return font;
                }
            }
        }
    }
    let candidates: &[&str] = &[
        #[cfg(target_os = "macos")]
        "/System/Library/Fonts/Supplemental/Courier New Bold.ttf",
        #[cfg(target_os = "macos")]
        "/System/Library/Fonts/Supplemental/Andale Mono.ttf",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/TTF/JetBrainsMonoNerdFont-Bold.ttf",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/TTF/JetBrainsMonoNerdFontMono-Bold.ttf",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/TTF/CaskaydiaMonoNerdFont-Bold.ttf",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/TTF/DejaVuSansMono-Bold.ttf",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/noto/NotoSansMono-Bold.ttf",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/liberation/LiberationMono-Bold.ttf",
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

pub(crate) fn cached_typewriter_font() -> &'static FontVec {
    static FONT: OnceLock<FontVec> = OnceLock::new();
    FONT.get_or_init(load_typewriter_font)
}

pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    device_lost: Arc<AtomicBool>,
}

impl GpuContext {
    pub fn is_device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Relaxed)
    }

    /// Returns `true` when `surface` reports at least one format compatible with the active GPU
    /// adapter. Checking this before `surface.configure` avoids panics when a Wayland/Vulkan
    /// window is unmapped, disconnected, or created on an incompatible output.
    pub fn is_surface_compatible(&self, surface: &wgpu::Surface<'_>) -> bool {
        !surface.get_capabilities(&self.adapter).formats.is_empty()
    }

    pub fn new_for_window(window: Arc<Window>) -> Result<(Self, wgpu::Surface<'static>), String> {
        let env_backends = wgpu::Backends::from_env();
        let primary_backends = env_backends.unwrap_or_else(wgpu::Backends::all);
        match Self::try_init_on_backends(window.clone(), primary_backends) {
            Ok(pair) => Ok(pair),
            Err(primary_err) => {
                // On Linux, if no explicit WGPU_BACKEND was requested and Vulkan initialization
                // fails (e.g. broken ICD or missing vulkan-swrast), retry once on OpenGL/EGL.
                #[cfg(target_os = "linux")]
                if env_backends.is_none() && primary_backends != wgpu::Backends::GL {
                    log::warn!(
                        "Primary GPU backend init failed ({primary_err}); retrying with OpenGL/EGL backend"
                    );
                    if let Ok(pair) = Self::try_init_on_backends(window, wgpu::Backends::GL) {
                        return Ok(pair);
                    }
                }
                Err(primary_err)
            }
        }
    }

    fn try_init_on_backends(
        window: Arc<Window>,
        backends: wgpu::Backends,
    ) -> Result<(Self, wgpu::Surface<'static>), String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            flags: wgpu::InstanceFlags::from_env_or_default(),
            ..Default::default()
        });
        let surface = instance
            .create_surface(window)
            .map_err(|e| format!("create_surface: {e}"))?;

        let candidates = [
            (wgpu::PowerPreference::LowPower, false),
            (wgpu::PowerPreference::HighPerformance, false),
            (wgpu::PowerPreference::None, false),
            (wgpu::PowerPreference::LowPower, true),
        ];

        let mut seen: Vec<(String, wgpu::Backend, u32, u32)> = Vec::new();
        let mut last_err = "No suitable GPU adapter found".to_string();

        for (power_preference, force_fallback_adapter) in candidates {
            if force_fallback_adapter && !seen.is_empty() {
                log::warn!(
                    "Hardware GPU adapter unavailable or incompatible; retrying with software fallback adapter"
                );
            }
            let Some(adapter) = pollster::block_on(instance.request_adapter(
                &wgpu::RequestAdapterOptions {
                    power_preference,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter,
                },
            )) else {
                continue;
            };

            let info = adapter.get_info();
            let key = (info.name.clone(), info.backend, info.vendor, info.device);
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);

            if surface.get_capabilities(&adapter).formats.is_empty() {
                last_err = format!(
                    "Adapter '{}' ({:?}) reported no compatible surface formats",
                    info.name, info.backend
                );
                log::warn!("{last_err}");
                continue;
            }

            let device_res = pollster::block_on(adapter.request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("tappy-device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                        .using_resolution(adapter.limits()),
                    memory_hints: wgpu::MemoryHints::MemoryUsage,
                },
                None,
            ));

            match device_res {
                Ok((device, queue)) => {
                    log::info!(
                        "Selected GPU adapter: {} ({:?}, {:?})",
                        info.name,
                        info.backend,
                        info.device_type
                    );

                    let device_lost = Arc::new(AtomicBool::new(false));
                    let lost_flag = device_lost.clone();
                    device.set_device_lost_callback(move |reason, msg| {
                        log::error!("GPU device lost ({reason:?}): {msg}");
                        lost_flag.store(true, Ordering::SeqCst);
                    });
                    device.on_uncaptured_error(Box::new(|err| {
                        log::error!("Uncaptured GPU error: {err}");
                    }));

                    return Ok((
                        Self {
                            instance,
                            adapter,
                            device,
                            queue,
                            device_lost,
                        },
                        surface,
                    ));
                }
                Err(e) => {
                    last_err = format!(
                        "request_device failed on '{}' ({:?}): {e}",
                        info.name, info.backend
                    );
                    log::warn!("{last_err}");
                }
            }
        }

        Err(last_err)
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
        let fallback_format = if prefer_srgb {
            wgpu::TextureFormat::Bgra8UnormSrgb
        } else {
            wgpu::TextureFormat::Bgra8Unorm
        };
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb() == prefer_srgb)
            .or_else(|| caps.formats.first().copied())
            .unwrap_or(fallback_format);
        let alpha_mode = choose_surface_alpha_mode(&caps.alpha_modes, transparent);
        let present_mode = choose_surface_present_mode(&caps.present_modes, transparent);
        if transparent {
            log::info!(
                "Configured transparent surface: format={format:?}, present_mode={present_mode:?}, alpha_mode={alpha_mode:?} (supported={:?})",
                caps.alpha_modes
            );
        }
        let max_dim = self.device.limits().max_texture_dimension_2d.max(1);
        wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.clamp(1, max_dim),
            height: height.clamp(1, max_dim),
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        }
    }
}

fn choose_surface_present_mode(
    supported: &[wgpu::PresentMode],
    transparent: bool,
) -> wgpu::PresentMode {
    if transparent && supported.contains(&wgpu::PresentMode::Mailbox) {
        wgpu::PresentMode::Mailbox
    } else if cfg!(target_os = "windows") && supported.contains(&wgpu::PresentMode::FifoRelaxed) {
        wgpu::PresentMode::FifoRelaxed
    } else if supported.contains(&wgpu::PresentMode::Fifo) {
        wgpu::PresentMode::Fifo
    } else {
        supported
            .first()
            .copied()
            .unwrap_or(wgpu::PresentMode::Fifo)
    }
}

/// Safely configures `surface` after validating that `config.format` is still supported by the
/// adapter and keeping `present_mode` / `alpha_mode` within current surface capabilities.
/// Returns `false` (skipping `surface.configure`) if the surface is temporarily incompatible.
fn safe_configure_surface(
    gpu: &GpuContext,
    surface: &wgpu::Surface<'_>,
    config: &mut wgpu::SurfaceConfiguration,
    transparent: bool,
) -> bool {
    if gpu.is_device_lost() || config.width == 0 || config.height == 0 {
        return false;
    }
    let caps = surface.get_capabilities(&gpu.adapter);
    if caps.formats.is_empty() || !caps.formats.contains(&config.format) {
        log::warn!(
            "Skipping surface configure: format {:?} unavailable (supported={:?})",
            config.format,
            caps.formats
        );
        return false;
    }
    if !caps.present_modes.is_empty() && !caps.present_modes.contains(&config.present_mode) {
        config.present_mode = choose_surface_present_mode(&caps.present_modes, transparent);
    }
    if !caps.alpha_modes.is_empty() && !caps.alpha_modes.contains(&config.alpha_mode) {
        config.alpha_mode = choose_surface_alpha_mode(&caps.alpha_modes, transparent);
    }
    surface.configure(&gpu.device, config);
    true
}

/// Decides whether to reconfigure the swapchain after `frame.present()`.
///
/// Always reconfigures on dimension mismatch, but at most once per `(width, height)` for
/// `VK_SUBOPTIMAL_KHR` without a size mismatch — avoiding 120 Hz swapchain thrashing on
/// Wayland/Hyprland fractional scaling or rotated outputs where drivers report `suboptimal`
/// on every frame.
fn should_reconfigure_after_present(
    suboptimal: bool,
    size_mismatch: bool,
    configured_size: (u32, u32),
    suboptimal_reconfigured_size: &mut Option<(u32, u32)>,
) -> bool {
    if size_mismatch {
        *suboptimal_reconfigured_size = None;
        return true;
    }
    if suboptimal {
        if *suboptimal_reconfigured_size != Some(configured_size) {
            *suboptimal_reconfigured_size = Some(configured_size);
            return true;
        }
        return false;
    }
    *suboptimal_reconfigured_size = None;
    false
}

/// Computes bounded retry delay after consecutive egui surface acquisition errors so hidden or
/// unmapped Wayland surfaces never spin the event loop at 100% CPU.
fn surface_error_retry_delay(consecutive_errors: u32, immediate_first: bool) -> std::time::Duration {
    match consecutive_errors {
        0 | 1 if immediate_first => std::time::Duration::ZERO,
        0..=2 => std::time::Duration::from_millis(16),
        3..=5 => std::time::Duration::from_millis(50),
        _ => std::time::Duration::from_millis(100),
    }
}

/// Chooses the surface composite alpha mode for transparent and opaque windows.
///
/// On macOS Metal, `wgpu-hal` only advertises `[Opaque, PostMultiplied]` and maps
/// `PostMultiplied` to `CAMetalLayer.setOpaque(NO)`. Skipping `PostMultiplied` falls back
/// to `Opaque`, turning the entire fullscreen overlay and toolbar solid black.
fn choose_surface_alpha_mode(
    supported: &[wgpu::CompositeAlphaMode],
    transparent: bool,
) -> wgpu::CompositeAlphaMode {
    let default_alpha = supported
        .first()
        .copied()
        .unwrap_or(wgpu::CompositeAlphaMode::Auto);
    if !transparent {
        return default_alpha;
    }
    for preferred in [
        wgpu::CompositeAlphaMode::PreMultiplied,
        wgpu::CompositeAlphaMode::PostMultiplied,
        wgpu::CompositeAlphaMode::Inherit,
    ] {
        if supported.contains(&preferred) {
            return preferred;
        }
    }
    default_alpha
}

const VB_MIN_CAPACITY: usize = 512;
const VB_SHRINK_THRESHOLD: usize = 32_768;
const VB_LOW_USAGE_FRAMES: u32 = 240;

/// Decides whether a dynamic GPU vertex buffer should grow, shrink, or stay at `current_capacity`,
/// respecting an upper `max_capacity` derived from the GPU device's `max_buffer_size` limit.
/// Returns `Some(0)` to release the GPU buffer entirely when usage stayed zero across the shrink window.
fn compute_vb_target_capacity_bounded(
    len: usize,
    current_capacity: usize,
    max_capacity: usize,
    low_usage_frames: &mut u32,
    peak_recent_len: &mut usize,
) -> Option<usize> {
    if max_capacity == 0 {
        return None;
    }
    let clamped_len = len.min(max_capacity);
    if clamped_len > current_capacity {
        *low_usage_frames = 0;
        *peak_recent_len = clamped_len;
        let next = clamped_len
            .checked_next_power_of_two()
            .unwrap_or(max_capacity)
            .max(VB_MIN_CAPACITY.min(max_capacity))
            .min(max_capacity);
        return if next != current_capacity {
            Some(next)
        } else {
            None
        };
    }
    if current_capacity > VB_SHRINK_THRESHOLD && clamped_len.saturating_mul(4) < current_capacity {
        *peak_recent_len = (*peak_recent_len).max(clamped_len);
        *low_usage_frames = low_usage_frames.saturating_add(1);
        if *low_usage_frames >= VB_LOW_USAGE_FRAMES {
            let peak = *peak_recent_len;
            *low_usage_frames = 0;
            *peak_recent_len = 0;
            if peak == 0 {
                return Some(0);
            }
            let min_cap = VB_MIN_CAPACITY.min(max_capacity);
            let max_shrunk = (current_capacity / 2).max(min_cap);
            let target = peak
                .saturating_mul(2)
                .checked_next_power_of_two()
                .unwrap_or(max_shrunk)
                .clamp(min_cap, max_shrunk);
            if target < current_capacity {
                return Some(target);
            }
        }
        return None;
    }
    *low_usage_frames = 0;
    *peak_recent_len = 0;
    None
}

#[cfg(test)]
fn compute_vb_target_capacity(
    len: usize,
    current_capacity: usize,
    low_usage_frames: &mut u32,
    peak_recent_len: &mut usize,
) -> Option<usize> {
    compute_vb_target_capacity_bounded(
        len,
        current_capacity,
        usize::MAX,
        low_usage_frames,
        peak_recent_len,
    )
}

struct DynamicVertexBuffer<T: Pod> {
    cpu: Vec<T>,
    gpu: Option<wgpu::Buffer>,
    capacity: usize,
    uploaded_len: u32,
    low_usage_frames: u32,
    peak_recent_len: usize,
    label: &'static str,
}

impl<T: Pod> DynamicVertexBuffer<T> {
    fn new(label: &'static str) -> Self {
        Self {
            cpu: Vec::new(),
            gpu: None,
            capacity: 0,
            uploaded_len: 0,
            low_usage_frames: 0,
            peak_recent_len: 0,
            label,
        }
    }

    fn clear(&mut self) {
        self.cpu.clear();
    }

    fn release_gpu(&mut self) {
        self.gpu = None;
        self.capacity = 0;
        self.uploaded_len = 0;
        self.low_usage_frames = 0;
        self.peak_recent_len = 0;
        if self.cpu.capacity() > VB_SHRINK_THRESHOLD {
            self.cpu.shrink_to(VB_MIN_CAPACITY);
        }
    }

    fn max_vertices(gpu: &GpuContext) -> usize {
        let elem = std::mem::size_of::<T>().max(1) as u64;
        (gpu.device.limits().max_buffer_size / elem)
            .min(u32::MAX as u64) as usize
    }

    fn upload(&mut self, gpu: &GpuContext) -> Option<(&wgpu::Buffer, u32)> {
        let max_cap = Self::max_vertices(gpu);
        let len = self.cpu.len().min(max_cap);
        if let Some(target_cap) = compute_vb_target_capacity_bounded(
            len,
            self.capacity,
            max_cap,
            &mut self.low_usage_frames,
            &mut self.peak_recent_len,
        ) {
            if target_cap == 0 {
                self.gpu = None;
                self.capacity = 0;
                self.uploaded_len = 0;
                // Also reclaim oversized CPU staging memory when board is cleared for a while.
                if self.cpu.capacity() > VB_SHRINK_THRESHOLD {
                    self.cpu.shrink_to(VB_MIN_CAPACITY);
                }
            } else {
                let byte_size = (target_cap as u64).saturating_mul(std::mem::size_of::<T>() as u64);
                self.gpu = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(self.label),
                    size: byte_size,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
                self.capacity = target_cap;
            }
        }
        if len == 0 {
            self.uploaded_len = 0;
            return None;
        }
        let upload_len = len.min(self.capacity);
        if upload_len == 0 {
            self.uploaded_len = 0;
            return None;
        }
        let buf = self.gpu.as_ref()?;
        gpu.queue
            .write_buffer(buf, 0, bytemuck::cast_slice(&self.cpu[..upload_len]));
        self.uploaded_len = upload_len as u32;
        Some((buf, self.uploaded_len))
    }

    /// Ticks low-usage shrink accounting for a static (non-dirty) vertex buffer, reallocating
    /// and re-uploading only when the shrink threshold is reached.
    fn tick_static_or_get(&mut self, gpu: &GpuContext) -> Option<(&wgpu::Buffer, u32)> {
        let max_cap = Self::max_vertices(gpu);
        let len = self.cpu.len().min(max_cap);
        if len > 0 && self.gpu.is_none() {
            return self.upload(gpu);
        }
        if self.capacity > VB_SHRINK_THRESHOLD && len.saturating_mul(4) < self.capacity {
            if let Some(target_cap) = compute_vb_target_capacity_bounded(
                len,
                self.capacity,
                max_cap,
                &mut self.low_usage_frames,
                &mut self.peak_recent_len,
            ) {
                if target_cap == 0 {
                    self.release_gpu();
                    return None;
                }
                let byte_size = (target_cap as u64).saturating_mul(std::mem::size_of::<T>() as u64);
                self.gpu = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(self.label),
                    size: byte_size,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
                self.capacity = target_cap;
                let upload_len = len.min(self.capacity);
                if upload_len == 0 {
                    self.uploaded_len = 0;
                    return None;
                }
                let buf = self.gpu.as_ref()?;
                gpu.queue
                    .write_buffer(buf, 0, bytemuck::cast_slice(&self.cpu[..upload_len]));
                self.uploaded_len = upload_len as u32;
                return Some((buf, self.uploaded_len));
            }
        }
        if self.uploaded_len == 0 {
            return None;
        }
        self.gpu.as_ref().map(|b| (b, self.uploaded_len))
    }
}

#[derive(Default)]
struct TessScratch {
    smoothed: Vec<Point>,
    clean: Vec<Point>,
    dirs: Vec<(f32, f32)>,
    left: Vec<[f32; 2]>,
    right: Vec<[f32; 2]>,
    scales: Vec<f32>,
    in_left: Vec<[f32; 2]>,
    in_right: Vec<[f32; 2]>,
    in_scales: Vec<f32>,
    sharp_joins: Vec<usize>,
}

/// Caches tessellated ink vertices so pointer movement at 120 Hz over a static/held board
/// avoids redundant quadratic Bezier subdivision and polyline tessellation.
#[derive(Default)]
struct InkTessCache {
    fingerprint: Option<u64>,
    vertices: Vec<ColorVertex>,
    #[cfg(test)]
    hits: u64,
    #[cfg(test)]
    misses: u64,
}

#[inline]
fn fnv1a_mix_u64(hash: &mut u64, val: u64) {
    for b in val.to_le_bytes() {
        *hash ^= b as u64;
        *hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
}

#[inline]
fn fnv1a_mix_u32(hash: &mut u64, val: u32) {
    for b in val.to_le_bytes() {
        *hash ^= b as u64;
        *hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
}

/// Fast O(strokes) structural fingerprint over `ink.version()`, stroke style, live opacity,
/// hover state, viewport scale/size, and O(1) endpoint/midpoint anchors per stroke.
/// Avoids hashing every vertex of every stroke at 120 Hz on static held boards while still
/// invalidating immediately on any InkCanvas mutation, active drawing, fade step, hover change,
/// or direct stroke point edit.
fn ink_cache_fingerprint(
    ink: &InkCanvas,
    now: Instant,
    hovered_stroke_index: Option<usize>,
    logical_size: [f32; 2],
    scale_factor: f32,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    fnv1a_mix_u64(&mut h, ink.version());
    fnv1a_mix_u64(&mut h, ink.strokes.len() as u64);
    fnv1a_mix_u64(
        &mut h,
        hovered_stroke_index.map_or(u64::MAX, |idx| idx as u64),
    );
    fnv1a_mix_u32(&mut h, (logical_size[0] * 10.0).round() as u32);
    fnv1a_mix_u32(&mut h, (logical_size[1] * 10.0).round() as u32);
    fnv1a_mix_u32(&mut h, (scale_factor * 100.0).round() as u32);

    for stroke in &ink.strokes {
        let alpha = stroke.opacity(now);
        let flags = (stroke.arrow as u32) | ((stroke.highlighter as u32) << 1);
        fnv1a_mix_u32(&mut h, flags);
        fnv1a_mix_u32(&mut h, alpha.to_bits());
        fnv1a_mix_u32(&mut h, stroke.width.to_bits());
        for c in stroke.color {
            fnv1a_mix_u32(&mut h, c.to_bits());
        }
        let n = stroke.points.len();
        fnv1a_mix_u64(&mut h, n as u64);
        if let Some(first) = stroke.points.first() {
            fnv1a_mix_u32(&mut h, first.x.to_bits());
            fnv1a_mix_u32(&mut h, first.y.to_bits());
        }
        if n > 2 {
            let mid = stroke.points[n / 2];
            fnv1a_mix_u32(&mut h, mid.x.to_bits());
            fnv1a_mix_u32(&mut h, mid.y.to_bits());
        }
        if n > 1 {
            if let Some(last) = stroke.points.last() {
                fnv1a_mix_u32(&mut h, last.x.to_bits());
                fnv1a_mix_u32(&mut h, last.y.to_bits());
            }
        }
    }
    h
}

impl InkTessCache {
    #[cfg(test)]
    fn emit_into(
        &mut self,
        out: &mut Vec<ColorVertex>,
        scratch: &mut TessScratch,
        ink: &InkCanvas,
        now: Instant,
        hovered_stroke_index: Option<usize>,
        viewport: ([f32; 2], f32),
    ) {
        let (logical_size, scale_factor) = viewport;
        let fp = ink_cache_fingerprint(ink, now, hovered_stroke_index, logical_size, scale_factor);
        self.emit_into_with_fp(out, scratch, ink, now, hovered_stroke_index, fp);
    }

    fn emit_into_with_fp(
        &mut self,
        out: &mut Vec<ColorVertex>,
        scratch: &mut TessScratch,
        ink: &InkCanvas,
        now: Instant,
        hovered_stroke_index: Option<usize>,
        fp: u64,
    ) {
        if ink.strokes.is_empty() {
            self.fingerprint = None;
            if !self.vertices.is_empty() {
                self.vertices.clear();
                if self.vertices.capacity() > VB_SHRINK_THRESHOLD {
                    self.vertices.shrink_to(VB_MIN_CAPACITY);
                }
            }
            return;
        }
        if self.fingerprint == Some(fp) {
            #[cfg(test)]
            {
                self.hits += 1;
            }
            out.extend_from_slice(&self.vertices);
            return;
        }
        #[cfg(test)]
        {
            self.misses += 1;
        }
        self.vertices.clear();
        tessellate_ink(&mut self.vertices, scratch, ink, now, hovered_stroke_index);
        self.fingerprint = Some(fp);
        out.extend_from_slice(&self.vertices);
    }
}

struct CachedHandTexture {
    bind_group: wgpu::BindGroup,
    src_w: u32,
    src_h: u32,
    padded_w: u32,
    padded_h: u32,
    last_used_frame: u64,
}

#[inline]
fn srgb_u8_to_linear(v: u8) -> f32 {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    let table = LUT.get_or_init(|| {
        let mut t = [0.0f32; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            let x = i as f32 / 255.0;
            *slot = if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            };
        }
        t
    });
    table[v as usize]
}

#[inline]
fn linear_to_srgb_u8(x: f32) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let s = if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

fn create_msaa_view(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    sample_count: u32,
) -> Option<wgpu::TextureView> {
    if sample_count <= 1 {
        return None;
    }
    let max_dim = device.limits().max_texture_dimension_2d.max(1);
    Some(
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("overlay-msaa-color"),
                size: wgpu::Extent3d {
                    width: width.clamp(1, max_dim),
                    height: height.clamp(1, max_dim),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default()),
    )
}

fn choose_overlay_msaa_samples(gpu: &GpuContext, format: wgpu::TextureFormat) -> u32 {
    // Software adapters (e.g. Windows WARP) pay 4x rasterization cost for MSAA even though all
    // overlay geometry already uses analytic per-pixel SDF antialiasing.
    if gpu.adapter.get_info().device_type == wgpu::DeviceType::Cpu {
        return 1;
    }
    let features = gpu.adapter.get_texture_format_features(format).flags;
    let supports_4x = features.contains(
        wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
            | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
    );
    if supports_4x {
        OVERLAY_MSAA_SAMPLES
    } else {
        1
    }
}

pub struct OverlayRenderer {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    msaa_samples: u32,
    msaa_size: (u32, u32),
    msaa_view: Option<wgpu::TextureView>,
    spotlight_pipeline: wgpu::RenderPipeline,
    color_pipeline: wgpu::RenderPipeline,
    tex_pipeline: wgpu::RenderPipeline,
    glyph_pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    tex_bind_group_layout: wgpu::BindGroupLayout,
    hand_sampler: wgpu::Sampler,
    glyph_atlas: GlyphAtlas,
    hand_bind_groups: HashMap<String, CachedHandTexture>,
    active_hand_style: Option<String>,
    frame_counter: u64,
    ink_vb: DynamicVertexBuffer<ColorVertex>,
    ink_vb_uploaded_fp: Option<u64>,
    ink_vb_dirty: bool,
    color_vb: DynamicVertexBuffer<ColorVertex>,
    glyph_vb: DynamicVertexBuffer<GlyphVertex>,
    tex_vb: DynamicVertexBuffer<TexVertex>,
    scratch: TessScratch,
    ink_cache: InkTessCache,
    presentation_visuals: PresentationVisuals,
    suboptimal_reconfigured_size: Option<(u32, u32)>,
}

impl OverlayRenderer {
    pub fn new(
        gpu: &GpuContext,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
        scale_factor: f32,
    ) -> Self {
        // On Windows DWM, 8-bit swapchains are composited as sRGB-premultiplied (`0 <= RGB <= A`).
        // Using `*Srgb` would hardware-encode `linear_to_srgb(c_lin * a) > a`, creating bright
        // fringes around antialiased edges. Using non-sRGB `Bgra8Unorm` selects the shaders'
        // exact sRGB-premultiplied path (`surface_params.x == 0.0`).
        let prefer_srgb = !cfg!(target_os = "windows");
        let mut config = gpu.surface_config(&surface, width, height, true, prefer_srgb);
        safe_configure_surface(gpu, &surface, &mut config, true);
        let msaa_samples = choose_overlay_msaa_samples(gpu, config.format);
        let msaa_size = (config.width, config.height);
        let msaa_view = create_msaa_view(
            &gpu.device,
            config.format,
            msaa_size.0,
            msaa_size.1,
            msaa_samples,
        );

        let msaa_state = wgpu::MultisampleState {
            count: msaa_samples,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };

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
                    spotlight_center: [0.0, 0.0],
                    spotlight_params: [170.0, 40.0, 0.0, 0.0],
                    surface_params: [
                        if config.format.is_srgb() { 1.0 } else { 0.0 },
                        if scale_factor.is_finite() {
                            scale_factor.clamp(1.0, 4.0)
                        } else {
                            1.0
                        },
                        0.0,
                        0.0,
                    ],
                    spotlight_extra: [240.0, 140.0, 18.0, 0.0],
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });

        let uniform_layout =
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("overlay-uniform-layout"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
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

        let spotlight_pipeline =
            gpu.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("spotlight-pipeline"),
                    layout: Some(&color_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_spotlight"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs_spotlight"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: config.format,
                            blend: Some(premul_blend),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: msaa_state,
                    multiview: None,
                    cache: None,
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
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x2,
                            1 => Float32x4,
                            2 => Float32x4,
                            3 => Float32x4
                        ],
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
                multisample: msaa_state,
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
                multisample: msaa_state,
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
                multisample: msaa_state,
                multiview: None,
                cache: None,
            });

        let anisotropy_clamp = if gpu
            .adapter
            .get_downlevel_capabilities()
            .flags
            .contains(wgpu::DownlevelFlags::ANISOTROPIC_FILTERING)
        {
            16
        } else {
            1
        };
        let hand_sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("hand-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            anisotropy_clamp,
            ..Default::default()
        });

        let glyph_sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glyph-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            anisotropy_clamp: 1,
            ..Default::default()
        });

        let glyph_atlas = GlyphAtlas::new(gpu, &tex_bind_group_layout, &glyph_sampler, scale_factor);

        Self {
            surface,
            config,
            msaa_samples,
            msaa_size,
            msaa_view,
            spotlight_pipeline,
            color_pipeline,
            tex_pipeline,
            glyph_pipeline,
            uniform_buffer,
            uniform_bind_group,
            tex_bind_group_layout,
            hand_sampler,
            glyph_atlas,
            hand_bind_groups: HashMap::new(),
            active_hand_style: None,
            frame_counter: 0,
            ink_vb: DynamicVertexBuffer::new("overlay-ink-vb"),
            ink_vb_uploaded_fp: None,
            ink_vb_dirty: false,
            color_vb: DynamicVertexBuffer::new("overlay-color-vb"),
            glyph_vb: DynamicVertexBuffer::new("overlay-glyph-vb"),
            tex_vb: DynamicVertexBuffer::new("overlay-tex-vb"),
            scratch: TessScratch::default(),
            ink_cache: InkTessCache::default(),
            presentation_visuals: PresentationVisuals::default(),
            suboptimal_reconfigured_size: None,
        }
    }

    pub fn is_fifo(&self) -> bool {
        self.config.present_mode == wgpu::PresentMode::Fifo
    }

    pub fn surface_size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn set_presentation_visuals(&mut self, visuals: PresentationVisuals) {
        self.presentation_visuals = visuals;
    }

    #[allow(dead_code)]
    pub fn presentation_visuals(&self) -> PresentationVisuals {
        self.presentation_visuals
    }

    pub fn resize(&mut self, gpu: &GpuContext, width: u32, height: u32) {
        if width == 0 || height == 0 || gpu.is_device_lost() {
            return;
        }
        let max_dim = gpu.device.limits().max_texture_dimension_2d.max(1);
        let w = width.clamp(1, max_dim);
        let h = height.clamp(1, max_dim);
        if self.config.width == w && self.config.height == h {
            return;
        }
        self.suboptimal_reconfigured_size = None;
        self.reconfigure_surface(gpu, w, h);
    }

    fn reconfigure_surface(&mut self, gpu: &GpuContext, phys_w: u32, phys_h: u32) {
        if phys_w == 0 || phys_h == 0 || gpu.is_device_lost() {
            return;
        }
        let max_dim = gpu.device.limits().max_texture_dimension_2d.max(1);
        let w = phys_w.clamp(1, max_dim);
        let h = phys_h.clamp(1, max_dim);
        self.config.width = w;
        self.config.height = h;
        if safe_configure_surface(gpu, &self.surface, &mut self.config, true) {
            self.msaa_size = (w, h);
            self.msaa_view =
                create_msaa_view(&gpu.device, self.config.format, w, h, self.msaa_samples);
        }
    }

    fn evict_inactive_hand_textures(&mut self) {
        let active = self.active_hand_style.clone();
        self.hand_bind_groups
            .retain(|k, _| active.as_deref() == Some(k.as_str()));
    }

    fn release_gpu_buffers_on_oom(&mut self) {
        self.evict_inactive_hand_textures();
        self.ink_vb.release_gpu();
        self.ink_vb_dirty = !self.ink_vb.cpu.is_empty();
        self.color_vb.release_gpu();
        self.glyph_vb.release_gpu();
        self.tex_vb.release_gpu();
    }

    /// Drops a cached GPU hand texture (e.g., when a custom hand is removed).
    pub fn evict_hand_texture(&mut self, style_id: &str) {
        self.hand_bind_groups.remove(style_id);
        if self.active_hand_style.as_deref() == Some(style_id) {
            self.active_hand_style = None;
        }
    }

    pub fn ensure_hand_texture(
        &mut self,
        gpu: &GpuContext,
        style_id: &str,
        asset: &HandAsset,
    ) {
        if gpu.is_device_lost() {
            return;
        }
        self.frame_counter = self.frame_counter.wrapping_add(1);
        let stamp = self.frame_counter;
        if let Some(entry) = self.hand_bind_groups.get_mut(style_id) {
            entry.last_used_frame = stamp;
            if self.active_hand_style.as_deref() != Some(style_id) {
                self.active_hand_style = Some(style_id.to_string());
            }
            return;
        }

        let (raw_w, raw_h) = asset.rgba.dimensions();
        if raw_w == 0 || raw_h == 0 {
            return;
        }
        let max_dim = gpu
            .device
            .limits()
            .max_texture_dimension_2d
            .max(HAND_TEX_PAD * 2 + 1);
        let max_src = max_dim.saturating_sub(HAND_TEX_PAD * 2).max(1);
        let resized_cow;
        let src_img = if raw_w > max_src || raw_h > max_src {
            let scale = max_src as f32 / raw_w.max(raw_h) as f32;
            let nw = ((raw_w as f32 * scale).floor() as u32).clamp(1, max_src);
            let nh = ((raw_h as f32 * scale).floor() as u32).clamp(1, max_src);
            resized_cow = image::imageops::resize(
                &asset.rgba,
                nw,
                nh,
                image::imageops::FilterType::Triangle,
            );
            &resized_cow
        } else {
            &asset.rgba
        };

        let (src_w, src_h) = src_img.dimensions();
        let padded_w = src_w + HAND_TEX_PAD * 2;
        let padded_h = src_h + HAND_TEX_PAD * 2;
        let mip_level_count = padded_w.max(padded_h).ilog2() + 1;

        // Convert straight-alpha sRGB source into padded linear-premultiplied RGBA f32.
        let mut level_lin = vec![[0.0f32; 4]; (padded_w * padded_h) as usize];
        let src_raw = src_img.as_raw();
        for y in 0..src_h {
            let dst_row = ((y + HAND_TEX_PAD) * padded_w + HAND_TEX_PAD) as usize;
            let src_row = (y * src_w) as usize * 4;
            for x in 0..src_w as usize {
                let si = src_row + x * 4;
                let a = src_raw[si + 3] as f32 / 255.0;
                if a > 0.0 {
                    level_lin[dst_row + x] = [
                        srgb_u8_to_linear(src_raw[si]) * a,
                        srgb_u8_to_linear(src_raw[si + 1]) * a,
                        srgb_u8_to_linear(src_raw[si + 2]) * a,
                        a,
                    ];
                }
            }
        }

        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hand-texture"),
            size: wgpu::Extent3d {
                width: padded_w,
                height: padded_h,
                depth_or_array_layers: 1,
            },
            mip_level_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let mut cur_w = padded_w;
        let mut cur_h = padded_h;
        let mut upload_bytes = Vec::with_capacity((padded_w * padded_h * 4) as usize);

        for mip in 0..mip_level_count {
            upload_bytes.clear();
            for px in &level_lin {
                upload_bytes.push(linear_to_srgb_u8(px[0]));
                upload_bytes.push(linear_to_srgb_u8(px[1]));
                upload_bytes.push(linear_to_srgb_u8(px[2]));
                upload_bytes.push((px[3].clamp(0.0, 1.0) * 255.0).round() as u8);
            }

            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: mip,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &upload_bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * cur_w),
                    rows_per_image: Some(cur_h),
                },
                wgpu::Extent3d {
                    width: cur_w,
                    height: cur_h,
                    depth_or_array_layers: 1,
                },
            );

            if mip + 1 < mip_level_count {
                let next_w = (cur_w / 2).max(1);
                let next_h = (cur_h / 2).max(1);
                let mut next_lin = vec![[0.0f32; 4]; (next_w * next_h) as usize];
                for ny in 0..next_h {
                    let sy0 = (ny * 2).min(cur_h - 1);
                    let sy1 = (sy0 + 1).min(cur_h - 1);
                    for nx in 0..next_w {
                        let sx0 = (nx * 2).min(cur_w - 1);
                        let sx1 = (sx0 + 1).min(cur_w - 1);
                        let p00 = level_lin[(sy0 * cur_w + sx0) as usize];
                        let p10 = level_lin[(sy0 * cur_w + sx1) as usize];
                        let p01 = level_lin[(sy1 * cur_w + sx0) as usize];
                        let p11 = level_lin[(sy1 * cur_w + sx1) as usize];
                        next_lin[(ny * next_w + nx) as usize] = [
                            (p00[0] + p10[0] + p01[0] + p11[0]) * 0.25,
                            (p00[1] + p10[1] + p01[1] + p11[1]) * 0.25,
                            (p00[2] + p10[2] + p01[2] + p11[2]) * 0.25,
                            (p00[3] + p10[3] + p01[3] + p11[3]) * 0.25,
                        ];
                    }
                }
                level_lin = next_lin;
                cur_w = next_w;
                cur_h = next_h;
            }
        }

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hand-texture-bg"),
            layout: &self.tex_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.hand_sampler),
                },
            ],
        });

        // Evict least-recently-used GPU hand textures so browsing all 36 styles bounds VRAM.
        while self.hand_bind_groups.len() >= MAX_CACHED_HAND_TEXTURES {
            if let Some(evict_id) = self
                .hand_bind_groups
                .iter()
                .min_by_key(|(_, v)| v.last_used_frame)
                .map(|(k, _)| k.clone())
            {
                self.hand_bind_groups.remove(&evict_id);
            } else {
                break;
            }
        }

        self.hand_bind_groups.insert(
            style_id.to_string(),
            CachedHandTexture {
                bind_group,
                src_w,
                src_h,
                padded_w,
                padded_h,
                last_used_frame: stamp,
            },
        );
        self.active_hand_style = Some(style_id.to_string());
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        gpu: &GpuContext,
        phys_size: (u32, u32),
        logical_w: f32,
        logical_h: f32,
        scale_factor: f32,
        ink: &InkCanvas,
        typewriter: &TypewriterOverlay,
        ripples: &[TapRipple],
        focus_stops: &[FocusStop],
        active_stop: Option<usize>,
        hand: Option<(&HandPose, &HandAsset)>,
        laser: Option<&LaserPose>,
        pointer_hidden: bool,
    ) -> bool {
        if phys_size.0 == 0 || phys_size.1 == 0 || gpu.is_device_lost() {
            return false;
        }
        self.resize(gpu, phys_size.0, phys_size.1);
        if self.config.width == 0 || self.config.height == 0 {
            return false;
        }
        let lw = if logical_w.is_finite() {
            logical_w.max(1.0)
        } else {
            1.0
        };
        let lh = if logical_h.is_finite() {
            logical_h.max(1.0)
        } else {
            1.0
        };
        let sf = if scale_factor.is_finite() {
            scale_factor.clamp(1.0, 4.0)
        } else {
            1.0
        };

        self.glyph_atlas.set_scale_factor(gpu, sf);

        let visuals = self.presentation_visuals;
        let spot_cx = if visuals.spotlight_center[0].is_finite() {
            visuals.spotlight_center[0]
        } else {
            lw * 0.5
        };
        let spot_cy = if visuals.spotlight_center[1].is_finite() {
            visuals.spotlight_center[1]
        } else {
            lh * 0.5
        };
        let spot_r = if visuals.spotlight_radius.is_finite() {
            visuals.spotlight_radius.max(1.0)
        } else {
            170.0
        };
        let spot_dim = if visuals.spotlight_dim_opacity.is_finite() {
            visuals.spotlight_dim_opacity.clamp(0.0, 0.95)
        } else {
            0.0
        };

        let spot_feather = if visuals.spotlight_feather.is_finite() {
            visuals.spotlight_feather.max(1.0)
        } else {
            40.0
        };
        let spot_hw = if visuals.spotlight_half_size[0].is_finite() {
            visuals.spotlight_half_size[0].max(20.0)
        } else {
            240.0
        };
        let spot_hh = if visuals.spotlight_half_size[1].is_finite() {
            visuals.spotlight_half_size[1].max(20.0)
        } else {
            140.0
        };
        let spot_rim = if visuals.spotlight_rim_opacity.is_finite() {
            visuals.spotlight_rim_opacity.clamp(0.0, 1.0)
        } else {
            0.0
        };

        gpu.queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::bytes_of(&Uniforms {
                screen_size: [lw, lh],
                spotlight_center: [spot_cx, spot_cy],
                spotlight_params: [
                    spot_r,
                    spot_feather,
                    spot_dim,
                    visuals.spotlight_shape.shader_mode(),
                ],
                surface_params: [
                    if self.config.format.is_srgb() { 1.0 } else { 0.0 },
                    sf,
                    spot_rim,
                    if visuals.spotlight_pinned { 1.0 } else { 0.0 },
                ],
                spotlight_extra: [spot_hw, spot_hh, 18.0, 0.0],
            }),
        );

        let now = Instant::now();
        self.color_vb.clear();
        self.glyph_vb.clear();
        self.tex_vb.clear();

        // Update dedicated static-ink CPU staging buffer only when the ink fingerprint changes.
        // `self.ink_vb_dirty` stays `true` until `self.ink_vb.upload(gpu)` actually runs after
        // `get_current_texture()` succeeds, so a failed/lost frame never skips the GPU upload.
        if ink.strokes.is_empty() {
            if self.ink_vb_uploaded_fp.is_some() || !self.ink_vb.cpu.is_empty() {
                self.ink_cache.fingerprint = None;
                self.ink_cache.vertices.clear();
                if self.ink_cache.vertices.capacity() > VB_SHRINK_THRESHOLD {
                    self.ink_cache.vertices.shrink_to(VB_MIN_CAPACITY);
                }
                self.ink_vb.clear();
                self.ink_vb_uploaded_fp = None;
                self.ink_vb_dirty = true;
            }
        } else {
            let fp = ink_cache_fingerprint(
                ink,
                now,
                visuals.hovered_stroke_index,
                [lw, lh],
                sf,
            );
            if self.ink_vb_uploaded_fp != Some(fp) {
                self.ink_vb.clear();
                self.ink_cache.emit_into_with_fp(
                    &mut self.ink_vb.cpu,
                    &mut self.scratch,
                    ink,
                    now,
                    visuals.hovered_stroke_index,
                    fp,
                );
                self.ink_vb_uploaded_fp = Some(fp);
                self.ink_vb_dirty = true;
            }
        }

        // Tessellate all glyph-atlas consumers (focus-stop badges + typewriter strips) inside one
        // shared atlas-generation retry loop so a mid-frame atlas wrap never leaves stale UVs.
        let glyph_color_start = self.color_vb.cpu.len();
        let glyph_vert_start = self.glyph_vb.cpu.len();
        for attempt in 0..2 {
            let gen_before = self.glyph_atlas.generation();
            if !focus_stops.is_empty() {
                tessellate_focus_stops(
                    &mut self.color_vb.cpu,
                    &mut self.glyph_vb.cpu,
                    &mut self.glyph_atlas,
                    gpu,
                    focus_stops,
                    active_stop,
                );
            }
            if !ripples.is_empty() {
                tessellate_tap_ripples(&mut self.color_vb.cpu, ripples, now);
            }
            for strip in typewriter.strips() {
                tessellate_strip(
                    &mut self.color_vb.cpu,
                    &mut self.glyph_vb.cpu,
                    &mut self.glyph_atlas,
                    gpu,
                    strip,
                    [lw, lh],
                    now,
                );
            }
            if self.glyph_atlas.generation() == gen_before || attempt == 1 {
                break;
            }
            self.color_vb.cpu.truncate(glyph_color_start);
            self.glyph_vb.cpu.truncate(glyph_vert_start);
        }
        if visuals.hold_indicator_active {
            tessellate_hold_indicator(&mut self.color_vb.cpu, lw);
        }
        if !pointer_hidden {
            if let Some(l) = laser {
                tessellate_laser(&mut self.color_vb.cpu, l);
            }
            if visuals.eraser_active {
                tessellate_eraser_cursor(
                    &mut self.color_vb.cpu,
                    visuals.eraser_pos,
                    visuals.eraser_radius,
                );
            }
        }

        let active_hand_tex = self
            .active_hand_style
            .as_deref()
            .and_then(|id| self.hand_bind_groups.get(id));

        if !pointer_hidden {
            if let (Some((pose, asset)), Some(cached_tex)) = (hand, active_hand_tex) {
                build_hand_quads(&mut self.tex_vb.cpu, pose, asset, cached_tex);
            }
        }

        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                log::warn!("Overlay surface lost/outdated; reconfiguring swapchain");
                self.reconfigure_surface(gpu, phys_size.0, phys_size.1);
                return false;
            }
            Err(wgpu::SurfaceError::Timeout) => {
                log::warn!("Overlay surface timed out acquiring next swapchain frame");
                return false;
            }
            Err(wgpu::SurfaceError::OutOfMemory) => {
                log::error!(
                    "Overlay surface out of GPU memory; evicting cached textures and GPU buffers"
                );
                self.release_gpu_buffers_on_oom();
                return false;
            }
            Err(wgpu::SurfaceError::Other) => {
                log::warn!("Overlay surface returned unexpected error; skipping frame");
                return false;
            }
        };
        let suboptimal = frame.suboptimal;
        let tex_size = frame.texture.size();
        let max_dim = gpu.device.limits().max_texture_dimension_2d.max(1);
        if tex_size.width == 0
            || tex_size.height == 0
            || tex_size.width > max_dim
            || tex_size.height > max_dim
        {
            drop(frame);
            self.reconfigure_surface(gpu, phys_size.0, phys_size.1);
            return false;
        }
        let size_mismatch =
            tex_size.width != self.config.width || tex_size.height != self.config.height;
        if self.msaa_samples > 1
            && (self.msaa_view.is_none() || self.msaa_size != (tex_size.width, tex_size.height))
        {
            self.msaa_size = (tex_size.width, tex_size.height);
            self.msaa_view = create_msaa_view(
                &gpu.device,
                self.config.format,
                tex_size.width,
                tex_size.height,
                self.msaa_samples,
            );
        }
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let ink_draw = if self.ink_vb_dirty {
            self.ink_vb_dirty = false;
            self.ink_vb.upload(gpu)
        } else {
            self.ink_vb.tick_static_or_get(gpu)
        };
        let color_draw = self.color_vb.upload(gpu);
        let glyph_draw = self.glyph_vb.upload(gpu);
        let tex_draw = if active_hand_tex.is_some() {
            self.tex_vb.upload(gpu)
        } else {
            None
        };

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("overlay-encoder"),
            });

        {
            let color_attachment = match self.msaa_view.as_ref() {
                Some(msaa) => wgpu::RenderPassColorAttachment {
                    view: msaa,
                    resolve_target: Some(&view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                },
                None => wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                },
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay-pass"),
                color_attachments: &[Some(color_attachment)],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            if visuals.spotlight_enabled && (spot_dim > 0.001 || spot_rim > 0.001) {
                pass.set_pipeline(&self.spotlight_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.draw(0..3, 0..1);
            }

            if let Some((vb, count)) = ink_draw {
                pass.set_pipeline(&self.color_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.draw(0..count, 0..1);
            }

            if let Some((vb, count)) = color_draw {
                pass.set_pipeline(&self.color_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.draw(0..count, 0..1);
            }

            if let Some((vb, count)) = glyph_draw {
                pass.set_pipeline(&self.glyph_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_bind_group(1, &self.glyph_atlas.bind_group, &[]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.draw(0..count, 0..1);
            }

            if let (Some((vb, count)), Some(cached_tex)) = (tex_draw, active_hand_tex) {
                pass.set_pipeline(&self.tex_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_bind_group(1, &cached_tex.bind_group, &[]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.draw(0..count, 0..1);
            }
        }

        gpu.queue.submit(Some(encoder.finish()));
        frame.present();
        if should_reconfigure_after_present(
            suboptimal,
            size_mismatch,
            (self.config.width, self.config.height),
            &mut self.suboptimal_reconfigured_size,
        ) {
            self.reconfigure_surface(gpu, phys_size.0, phys_size.1);
        }
        true
    }
}

fn build_hand_quads(
    out: &mut Vec<TexVertex>,
    pose: &HandPose,
    asset: &HandAsset,
    tex: &CachedHandTexture,
) {
    if !pose.grip_x.is_finite()
        || !pose.grip_y.is_finite()
        || !pose.rotation.is_finite()
        || !pose.anchor_x_frac.is_finite()
        || !pose.width.is_finite()
        || !pose.hand_len.is_finite()
        || !pose.rod_len.is_finite()
        || pose.width <= 0.01
        || pose.hand_len <= 0.01
        || pose.rod_len < 0.0
        || tex.padded_w == 0
        || tex.padded_h == 0
    {
        return;
    }

    let m = &asset.metrics;
    let pw = tex.padded_w as f32;
    let ph = tex.padded_h as f32;
    let sw = tex.src_w as f32;
    let sh = tex.src_h as f32;
    let pad = HAND_TEX_PAD as f32;
    let map_u = |u: f32| (pad + u * sw) / pw;
    let map_v = |v: f32| (pad + v * sh) / ph;

    let u0 = map_u(0.0);
    let u1 = map_u(1.0);
    let hand_top_n = if m.hand_top.is_finite() { m.hand_top.clamp(0.0, 1.0) } else { 0.0 };
    let wrist_n = if m.wrist.is_finite() { m.wrist.clamp(hand_top_n, 1.0) } else { 0.5 };
    let rod_end_n = if m.rod_end.is_finite() { m.rod_end.clamp(wrist_n, 1.0) } else { 1.0 };
    let v_hand_top = map_v(hand_top_n);
    let v_wrist = map_v(wrist_n);
    let v_rod_end = map_v(rod_end_n);
    let has_rod = pose.rod_len > 0.01 && v_rod_end > v_wrist;

    let rod_corners = pose.quad_corners(0.0, pose.rod_len);
    let hand_corners = pose.quad_corners(pose.rod_len, pose.rod_len + pose.hand_len);

    // Shadow pass first (expanded in local space so Gaussian blur never clips at quad edges).
    if pose.shadow_opacity.is_finite()
        && pose.shadow_opacity > 0.001
        && pose.shadow_offset_x.is_finite()
        && pose.shadow_offset_y.is_finite()
    {
        let blur_px = if pose.shadow_radius.is_finite() {
            pose.shadow_radius.clamp(0.0, 28.0)
        } else {
            0.0
        };
        let shadow_alpha = pose.shadow_opacity.clamp(0.0, 1.0);
        // Pass `v_rod_end` in params.w so rod drop shadows never sample handle pixels below the rod.
        let shadow_params = [1.0, shadow_alpha, blur_px, v_rod_end];
        let pad_px = blur_px * 1.4;
        let x_left = -pose.anchor_x_frac * pose.width;
        let x_right = (1.0 - pose.anchor_x_frac) * pose.width;
        let u_span = u1 - u0;
        let du = (pad_px / pose.width.max(1.0)) * u_span;
        let su0 = u0 - du;
        let su1 = u1 + du;

        let make_shadow_quad = |y_bot: f32, y_top: f32, pad_bot: f32, pad_top: f32, vt: f32, vb: f32| {
            let h = (y_top - y_bot).max(1.0);
            let v_span = vb - vt;
            let sv_top = vt - (pad_top / h) * v_span;
            let sv_bot = vb + (pad_bot / h) * v_span;
            let c = [
                pose.local_to_screen(x_left - pad_px, y_top + pad_top),
                pose.local_to_screen(x_right + pad_px, y_top + pad_top),
                pose.local_to_screen(x_right + pad_px, y_bot - pad_bot),
                pose.local_to_screen(x_left - pad_px, y_bot - pad_bot),
            ]
            .map(|(x, y)| (x + pose.shadow_offset_x, y + pose.shadow_offset_y));
            (c, sv_top, sv_bot)
        };

        if has_rod {
            let (s_rod, srv_t, srv_b) =
                make_shadow_quad(0.0, pose.rod_len, pad_px, 0.0, v_wrist, v_rod_end);
            push_tex_quad(out, s_rod, su0, su1, srv_t, srv_b, shadow_params);
        }

        let (s_hand, shv_t, shv_b) = make_shadow_quad(
            pose.rod_len,
            pose.rod_len + pose.hand_len,
            if has_rod { 0.0 } else { pad_px },
            pad_px,
            v_hand_top,
            v_wrist,
        );
        push_tex_quad(out, s_hand, su0, su1, shv_t, shv_b, shadow_params);
    }

    // Main rod + hand pass.
    let normal_params = [0.0, 1.0, 0.0, 0.0];
    if has_rod {
        push_tex_quad(out, rod_corners, u0, u1, v_wrist, v_rod_end, normal_params);
    }
    push_tex_quad(out, hand_corners, u0, u1, v_hand_top, v_wrist, normal_params);
}

fn push_tex_quad(
    out: &mut Vec<TexVertex>,
    corners: [(f32, f32); 4], // [tl, tr, br, bl]
    u_left: f32,
    u_right: f32,
    v_top: f32,
    v_bottom: f32,
    params: [f32; 4],
) {
    let tl = TexVertex { pos: [corners[0].0, corners[0].1], uv: [u_left, v_top], params };
    let tr = TexVertex { pos: [corners[1].0, corners[1].1], uv: [u_right, v_top], params };
    let br = TexVertex { pos: [corners[2].0, corners[2].1], uv: [u_right, v_bottom], params };
    let bl = TexVertex { pos: [corners[3].0, corners[3].1], uv: [u_left, v_bottom], params };
    out.extend_from_slice(&[tl, tr, br, tl, br, bl]);
}

fn tessellate_ink(
    out: &mut Vec<ColorVertex>,
    scratch: &mut TessScratch,
    ink: &InkCanvas,
    now: Instant,
    hovered_stroke_index: Option<usize>,
) {
    // Pass 0: translucent highlighter strokes underneath so opaque ink stays crisp on top.
    for (idx, stroke) in ink.strokes.iter().enumerate() {
        if stroke.highlighter || stroke.color[3] < 0.9 {
            tessellate_single_stroke(out, scratch, stroke, now, hovered_stroke_index == Some(idx));
        }
    }
    // Pass 1: opaque pen / arrow strokes on top.
    for (idx, stroke) in ink.strokes.iter().enumerate() {
        if !(stroke.highlighter || stroke.color[3] < 0.9) {
            tessellate_single_stroke(out, scratch, stroke, now, hovered_stroke_index == Some(idx));
        }
    }
}

fn tessellate_single_stroke(
    out: &mut Vec<ColorVertex>,
    scratch: &mut TessScratch,
    stroke: &InkStroke,
    now: Instant,
    is_hovered: bool,
) {
    let alpha = stroke.opacity(now);
    if alpha <= 0.005 || stroke.points.is_empty() || !stroke.width.is_finite() || stroke.width <= 0.0
    {
        return;
    }
    stroke.smoothed_points_into(&mut scratch.smoothed);
    let r = stroke.width * 0.5;
    let is_highlighter = stroke.highlighter || stroke.color[3] < 0.9;

    if is_hovered {
        // Glowing red/coral delete highlight halo around the hovered stroke.
        let halo_outer = [1.0, 0.26, 0.22, 0.36 * alpha];
        let halo_inner = [1.0, 0.34, 0.28, 0.88 * alpha];
        tessellate_polyline_scratch(out, scratch, (0.0, 0.0), r + 4.5, halo_outer, 3.0);
        tessellate_polyline_scratch(out, scratch, (0.0, 0.0), r + 2.0, halo_inner, 0.8);
    } else if !is_highlighter {
        // Subtle soft drop shadow underneath opaque ink strokes (zero extra Vec allocs).
        let shadow_col = [0.0, 0.0, 0.0, 0.18 * alpha];
        tessellate_polyline_scratch(out, scratch, (1.0, 1.5), r, shadow_col, 1.8);
    }

    let col = [
        stroke.color[0],
        stroke.color[1],
        stroke.color[2],
        stroke.color[3] * alpha,
    ];
    // Zero extra feather on pen strokes for razor-sharp 1-physical-pixel Retina AA.
    let feather = if is_highlighter { 0.35 } else { 0.0 };
    tessellate_polyline_scratch(out, scratch, (0.0, 0.0), r, col, feather);

    if let Some(wings) = stroke.arrowhead_segments() {
        for (a, b) in wings {
            scratch.smoothed.clear();
            scratch.smoothed.push(a);
            scratch.smoothed.push(b);
            if is_hovered {
                let halo_outer = [1.0, 0.26, 0.22, 0.36 * alpha];
                let halo_inner = [1.0, 0.34, 0.28, 0.88 * alpha];
                tessellate_polyline_scratch(out, scratch, (0.0, 0.0), r + 4.5, halo_outer, 3.0);
                tessellate_polyline_scratch(out, scratch, (0.0, 0.0), r + 2.0, halo_inner, 0.8);
            } else if !is_highlighter {
                let shadow_col = [0.0, 0.0, 0.0, 0.18 * alpha];
                tessellate_polyline_scratch(out, scratch, (1.0, 1.5), r, shadow_col, 1.8);
            }
            tessellate_polyline_scratch(out, scratch, (0.0, 0.0), r, col, feather);
        }
    }
}

fn tessellate_eraser_cursor(out: &mut Vec<ColorVertex>, pos: [f32; 2], radius: f32) {
    if !pos[0].is_finite() || !pos[1].is_finite() {
        return;
    }
    let r = if radius.is_finite() {
        radius.max(6.0)
    } else {
        22.0
    };
    let [cx, cy] = pos;
    // Subtle translucent coral-red reach fill.
    push_disc(out, cx, cy, r, [1.0, 0.26, 0.24, 0.12], 0.8);
    // Soft dark outer contrast ring so the cursor reads cleanly on light slides.
    push_ring(out, cx, cy, r + 1.0, 1.5, [0.0, 0.0, 0.0, 0.36]);
    // Crisp analytic-SDF dashed coral-red ring showing exact erase reach.
    push_dashed_ring(out, [cx, cy], r, 2.0, [1.0, 0.34, 0.30, 0.92], 16, 0.62);
    // Tiny center pinpoint dot.
    push_disc(out, cx, cy, 2.0, [1.0, 0.95, 0.95, 0.88], 0.2);
}

fn tessellate_tap_ripples(out: &mut Vec<ColorVertex>, ripples: &[TapRipple], now: Instant) {
    for r in ripples {
        let u = r.progress(now);
        if u >= 1.0 || !r.x.is_finite() || !r.y.is_finite() {
            continue;
        }
        let ease = 1.0 - (1.0 - u) * (1.0 - u);
        let fade = (1.0 - u) * (1.0 - u);
        // Primary expanding analytic SDF ring
        let outer_r = 8.0 + ease * 34.0;
        let outer_t = 3.2 * (1.0 - 0.55 * u);
        push_ring(
            out,
            r.x,
            r.y,
            outer_r,
            outer_t,
            [r.color[0], r.color[1], r.color[2], 0.85 * fade],
        );
        // Subtle white inner echo ring for crisp legibility on dark & light backgrounds
        let inner_r = 5.0 + ease * 21.0;
        push_ring(
            out,
            r.x,
            r.y,
            inner_r,
            1.6 * (1.0 - 0.5 * u),
            [1.0, 1.0, 1.0, 0.55 * fade],
        );
    }
}

fn tessellate_focus_stops(
    color_out: &mut Vec<ColorVertex>,
    glyph_out: &mut Vec<GlyphVertex>,
    atlas: &mut GlyphAtlas,
    gpu: &GpuContext,
    stops: &[FocusStop],
    active_stop: Option<usize>,
) {
    let badge_font_px = 13.0_f32;
    let badge_ascent = atlas.ascent_for(badge_font_px);
    for (idx, stop) in stops.iter().enumerate() {
        let is_active = active_stop == Some(idx);
        let cx = stop.x;
        let cy = stop.y;
        if !cx.is_finite() || !cy.is_finite() {
            continue;
        }
        let r = if is_active { 14.0 } else { 11.5 };
        if is_active {
            // Soft warm gold halo around active Focus Stop beacon
            push_disc(color_out, cx, cy, r + 6.0, [0.98, 0.78, 0.28, 0.22], 3.0);
            push_ring(color_out, cx, cy, r + 2.5, 2.0, [0.98, 0.78, 0.28, 0.92]);
            push_disc(color_out, cx, cy, r, [0.10, 0.10, 0.14, 0.92], 0.3);
        } else {
            push_ring(color_out, cx, cy, r + 1.0, 1.4, [0.45, 0.80, 1.0, 0.62]);
            push_disc(color_out, cx, cy, r, [0.09, 0.09, 0.13, 0.78], 0.3);
        }

        // Format 1..=999 without per-frame heap allocation.
        let mut digits = [0u8; 4];
        let mut n = (idx + 1).min(999);
        let mut digit_count = 0usize;
        while n > 0 && digit_count < digits.len() {
            digits[digit_count] = (n % 10) as u8;
            n /= 10;
            digit_count += 1;
        }
        let mut glyphs = [CachedGlyph {
            u0: 0.0,
            v0: 0.0,
            u1: 0.0,
            v1: 0.0,
            min_x: 0.0,
            min_y: 0.0,
            w: 0.0,
            h: 0.0,
            advance: 0.0,
            empty: true,
        }; 4];
        let mut total_w = 0.0_f32;
        for i in 0..digit_count {
            let ch = (b'0' + digits[digit_count - 1 - i]) as char;
            let g = atlas.get_or_rasterize(gpu, ch, badge_font_px);
            total_w += g.advance;
            glyphs[i] = g;
        }
        let mut pen_x = cx - total_w * 0.5;
        let pen_y = cy + badge_ascent * 0.38;
        let text_col = if is_active {
            [0.99, 0.86, 0.42, 0.98]
        } else {
            [0.92, 0.96, 1.0, 0.88]
        };
        for g in glyphs.iter().copied().take(digit_count) {
            if !g.empty {
                let left = pen_x + g.min_x;
                let top = pen_y + g.min_y;
                let right = left + g.w;
                let bottom = top + g.h;
                push_glyph_quad(
                    glyph_out,
                    [[left, top], [right, top], [right, bottom], [left, bottom]],
                    g,
                    text_col,
                );
            }
            pen_x += g.advance;
        }
    }
}

fn tessellate_hold_indicator(out: &mut Vec<ColorVertex>, logical_w: f32) {
    if !logical_w.is_finite() || logical_w <= 0.0 {
        return;
    }
    let w = 52.0_f32;
    let h = 3.5_f32;
    let x = (logical_w - w) * 0.5;
    let y = 7.0_f32;
    let id = |px: f32, py: f32| [px, py];
    // Subtle warm amber glow + pill at top-center indicating persistent Hold Ink mode.
    push_rounded_rect_xform(
        out,
        [x - 4.0, y - 2.5, w + 8.0, h + 5.0],
        4.5,
        [0.98, 0.78, 0.28, 0.22],
        2.5,
        &id,
    );
    push_rounded_rect_xform(
        out,
        [x, y, w, h],
        1.75,
        [0.98, 0.78, 0.28, 0.85],
        0.0,
        &id,
    );
}

fn push_dashed_ring(
    out: &mut Vec<ColorVertex>,
    center: [f32; 2],
    radius: f32,
    thickness: f32,
    color: [f32; 4],
    dashes: usize,
    duty_cycle: f32,
) {
    let [cx, cy] = center;
    if !cx.is_finite()
        || !cy.is_finite()
        || !radius.is_finite()
        || !thickness.is_finite()
        || radius <= 0.0
        || thickness <= 0.0
    {
        return;
    }
    let duty = if duty_cycle.is_finite() {
        duty_cycle.clamp(0.1, 0.95)
    } else {
        0.5
    };
    let half_t = thickness.max(0.5) * 0.5;
    let ext = radius + half_t + 2.0;
    let sdf = [4.0, half_t, dashes.max(4) as f32, duty];
    let v0 = ColorVertex { pos: [cx - ext, cy - ext], color, aa: [-ext, -ext, radius, 0.0], sdf };
    let v1 = ColorVertex { pos: [cx + ext, cy - ext], color, aa: [ext, -ext, radius, 0.0], sdf };
    let v2 = ColorVertex { pos: [cx + ext, cy + ext], color, aa: [ext, ext, radius, 0.0], sdf };
    let v3 = ColorVertex { pos: [cx - ext, cy + ext], color, aa: [-ext, ext, radius, 0.0], sdf };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

fn tessellate_polyline_scratch(
    out: &mut Vec<ColorVertex>,
    scratch: &mut TessScratch,
    offset: (f32, f32),
    radius: f32,
    color: [f32; 4],
    extra_feather: f32,
) {
    let (ox_off, oy_off) = offset;
    if scratch.smoothed.is_empty()
        || !ox_off.is_finite()
        || !oy_off.is_finite()
        || !radius.is_finite()
        || radius <= 0.0
    {
        return;
    }
    let extra_feather = if extra_feather.is_finite() {
        extra_feather.max(0.0)
    } else {
        0.0
    };
    let min_step = if color[3] < 0.9 {
        (radius * 0.25).clamp(0.5, 4.0)
    } else {
        0.5
    };
    scratch.clean.clear();
    let mut last_finite = None;
    for &p in &scratch.smoothed {
        if !p.x.is_finite() || !p.y.is_finite() {
            continue;
        }
        last_finite = Some(p);
        if let Some(&last) = scratch.clean.last() {
            if last.dist(p) < min_step {
                continue;
            }
        }
        scratch.clean.push(p);
    }
    if let (Some(orig_last), Some(&clean_last)) = (last_finite, scratch.clean.last()) {
        if orig_last.dist(clean_last) >= 0.5 {
            scratch.clean.push(orig_last);
        }
    }
    let n = scratch.clean.len();
    if n == 0 {
        return;
    }
    if n == 1 {
        push_disc(
            out,
            scratch.clean[0].x + ox_off,
            scratch.clean[0].y + oy_off,
            radius,
            color,
            extra_feather,
        );
        return;
    }

    let pad = 1.5 + extra_feather;
    let outer_r = radius + pad;
    scratch.dirs.clear();
    for w in scratch.clean.windows(2) {
        let dx = w[1].x - w[0].x;
        let dy = w[1].y - w[0].y;
        let len = dx.hypot(dy).max(1e-5);
        scratch.dirs.push((dx / len, dy / len));
    }

    scratch.left.clear();
    scratch.right.clear();
    scratch.scales.clear();
    scratch.in_left.clear();
    scratch.in_right.clear();
    scratch.in_scales.clear();
    scratch.sharp_joins.clear();
    for i in 0..n {
        let p = scratch.clean[i];
        let ((in_ox, in_oy, in_perp), (out_ox, out_oy, out_perp)) = if i == 0 {
            let (dx, dy) = scratch.dirs[0];
            let edge = (-dy * outer_r, dx * outer_r, outer_r);
            (edge, edge)
        } else if i == n - 1 {
            let (dx, dy) = scratch.dirs[n - 2];
            let edge = (-dy * outer_r, dx * outer_r, outer_r);
            (edge, edge)
        } else {
            let (dx0, dy0) = scratch.dirs[i - 1];
            let (dx1, dy1) = scratch.dirs[i];
            let (n0x, n0y) = (-dy0, dx0);
            let (n1x, n1y) = (-dy1, dx1);
            let bx = n0x + n1x;
            let by = n0y + n1y;
            let blen = bx.hypot(by);
            if blen < 0.1 {
                // Sharp ~180° reversal: decouple incoming end edge (n0) from outgoing start edge
                // (n1) so neither ribbon quad ever twists into a self-intersecting bowtie.
                scratch.sharp_joins.push(i);
                (
                    (n0x * outer_r, n0y * outer_r, outer_r),
                    (n1x * outer_r, n1y * outer_r, outer_r),
                )
            } else {
                let mx = bx / blen;
                let my = by / blen;
                let true_dot = (mx * n0x + my * n0y).max(0.0);
                if true_dot < 0.55 {
                    scratch.sharp_joins.push(i);
                }
                let dot = true_dot.max(0.55);
                let scale = (outer_r / dot).min(outer_r * 1.8);
                // Perpendicular distance from segment centerline along the miter vector is
                // `true_dot * scale` (= `outer_r` for unclamped miters), avoiding corner pinching.
                let perp = (true_dot * scale).min(outer_r);
                let edge = (mx * scale, my * scale, perp);
                (edge, edge)
            }
        };
        scratch
            .in_left
            .push([p.x + ox_off + in_ox, p.y + oy_off + in_oy]);
        scratch
            .in_right
            .push([p.x + ox_off - in_ox, p.y + oy_off - in_oy]);
        scratch.in_scales.push(in_perp);
        scratch
            .left
            .push([p.x + ox_off + out_ox, p.y + oy_off + out_oy]);
        scratch
            .right
            .push([p.x + ox_off - out_ox, p.y + oy_off - out_oy]);
        scratch.scales.push(out_perp);
    }

    let sdf = [1.0, 0.0, 0.0, 0.0];
    for i in 0..(n - 1) {
        let s0 = scratch.scales[i];
        let s1 = scratch.in_scales[i + 1];
        let v0 = ColorVertex {
            pos: scratch.left[i],
            color,
            aa: [-s0, 0.0, radius, extra_feather],
            sdf,
        };
        let v1 = ColorVertex {
            pos: scratch.right[i],
            color,
            aa: [s0, 0.0, radius, extra_feather],
            sdf,
        };
        let v2 = ColorVertex {
            pos: scratch.in_right[i + 1],
            color,
            aa: [s1, 0.0, radius, extra_feather],
            sdf,
        };
        let v3 = ColorVertex {
            pos: scratch.in_left[i + 1],
            color,
            aa: [-s1, 0.0, radius, extra_feather],
            sdf,
        };
        out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
    }

    // Round outer-apex caps on sharp hairpin bends (> ~113°) so clamped miters never look notched.
    for &ji in &scratch.sharp_joins {
        let p = scratch.clean[ji];
        let (dx0, dy0) = scratch.dirs[ji - 1];
        let (dx1, dy1) = scratch.dirs[ji];
        let apex_x = dx0 - dx1;
        let apex_y = dy0 - dy1;
        let apex_angle = if apex_x.hypot(apex_y) > 1e-4 {
            apex_y.atan2(apex_x)
        } else {
            dy0.atan2(dx0)
        };
        push_half_disc(
            out,
            [p.x + ox_off, p.y + oy_off],
            radius,
            apex_angle,
            color,
            10,
            extra_feather,
        );
    }

    // Semicircular end caps that abut the ribbon edge without overlapping it.
    let (s_dx, s_dy) = scratch.dirs[0];
    let start_angle = (-s_dy).atan2(-s_dx);
    push_half_disc(
        out,
        [scratch.clean[0].x + ox_off, scratch.clean[0].y + oy_off],
        radius,
        start_angle,
        color,
        12,
        extra_feather,
    );

    let (e_dx, e_dy) = scratch.dirs[n - 2];
    let end_angle = e_dy.atan2(e_dx);
    push_half_disc(
        out,
        [scratch.clean[n - 1].x + ox_off, scratch.clean[n - 1].y + oy_off],
        radius,
        end_angle,
        color,
        12,
        extra_feather,
    );
}

fn push_half_disc(
    out: &mut Vec<ColorVertex>,
    center: [f32; 2],
    radius: f32,
    center_angle: f32,
    color: [f32; 4],
    segments: usize,
    extra_feather: f32,
) {
    let [cx, cy] = center;
    if !cx.is_finite()
        || !cy.is_finite()
        || !radius.is_finite()
        || !center_angle.is_finite()
        || radius <= 0.0
    {
        return;
    }
    let segments = segments.max(2);
    let extra_feather = if extra_feather.is_finite() {
        extra_feather.max(0.0)
    } else {
        0.0
    };
    // Circumscribe the arc slightly so wide highlighter caps never chord-clip.
    let chord_fix = 1.0 / (std::f32::consts::PI / (2.0 * segments as f32)).cos();
    let outer_r = (radius + 1.5 + extra_feather) * chord_fix;
    let sdf = [1.0, 0.0, 0.0, 0.0];
    let center_v = ColorVertex {
        pos: [cx, cy],
        color,
        aa: [0.0, 0.0, radius, extra_feather],
        sdf,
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
            sdf,
        };
        let v1 = ColorVertex {
            pos: [cx + dx1, cy + dy1],
            color,
            aa: [dx1, dy1, radius, extra_feather],
            sdf,
        };
        out.extend_from_slice(&[center_v, v0, v1]);
    }
}

fn tessellate_laser(out: &mut Vec<ColorVertex>, laser: &LaserPose) {
    if !laser.x.is_finite()
        || !laser.y.is_finite()
        || !laser.radius.is_finite()
        || !laser.core_radius.is_finite()
        || !laser.glow_radius.is_finite()
        || laser.radius <= 0.0
    {
        return;
    }
    let glow_r = laser.glow_radius.max(0.0);
    let core_r = laser.core_radius.max(0.0);
    // Continuous band-free radial glow aura (outer soft halo + inner intense glow).
    push_disc(
        out,
        laser.x,
        laser.y,
        laser.radius,
        [1.0, 0.16, 0.12, 0.28],
        glow_r,
    );
    push_disc(
        out,
        laser.x,
        laser.y,
        laser.radius,
        [1.0, 0.16, 0.12, 0.42],
        glow_r * 0.45,
    );
    // Crisp red laser body.
    push_disc(out, laser.x, laser.y, laser.radius, [1.0, 0.16, 0.12, 1.0], 0.25);
    // Bright hot core.
    push_disc(
        out,
        laser.x,
        laser.y,
        core_r,
        [1.0, 0.86, 0.82, 0.96],
        0.35,
    );
}

fn push_disc(
    out: &mut Vec<ColorVertex>,
    cx: f32,
    cy: f32,
    radius: f32,
    color: [f32; 4],
    extra_feather: f32,
) {
    if !cx.is_finite() || !cy.is_finite() || !radius.is_finite() || radius < 0.0 {
        return;
    }
    let extra_feather = if extra_feather.is_finite() {
        extra_feather.max(0.0)
    } else {
        0.0
    };
    let ext = radius + 1.5 + extra_feather;
    let sdf = [1.0, 0.0, 0.0, 0.0];
    let v0 = ColorVertex {
        pos: [cx - ext, cy - ext],
        color,
        aa: [-ext, -ext, radius, extra_feather],
        sdf,
    };
    let v1 = ColorVertex {
        pos: [cx + ext, cy - ext],
        color,
        aa: [ext, -ext, radius, extra_feather],
        sdf,
    };
    let v2 = ColorVertex {
        pos: [cx + ext, cy + ext],
        color,
        aa: [ext, ext, radius, extra_feather],
        sdf,
    };
    let v3 = ColorVertex {
        pos: [cx - ext, cy + ext],
        color,
        aa: [-ext, ext, radius, extra_feather],
        sdf,
    };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}

/// Reusable egui + wgpu window surface for the floating toolbar and Settings windows.
pub struct EguiWindow {
    // Drop `surface` before `window` so the GPU swapchain tears down while `wl_surface` is alive.
    surface: wgpu::Surface<'static>,
    pub window: Arc<Window>,
    config: wgpu::SurfaceConfiguration,
    pub ctx: egui::Context,
    pub state: egui_winit::State,
    renderer: egui_wgpu::Renderer,
    transparent: bool,
    suboptimal_reconfigured_size: Option<(u32, u32)>,
    consecutive_surface_errors: u32,
}

impl EguiWindow {
    pub fn new(gpu: &GpuContext, window: Arc<Window>, transparent: bool) -> Result<Self, String> {
        if gpu.is_device_lost() {
            return Err("GPU device lost".into());
        }
        let size = window.inner_size();
        let surface = gpu
            .instance
            .create_surface(window.clone())
            .map_err(|e| format!("create_surface: {e}"))?;
        if !gpu.is_surface_compatible(&surface) {
            return Err("Surface is incompatible with active GPU adapter".into());
        }
        let mut config = gpu.surface_config(&surface, size.width, size.height, transparent, false);
        if !safe_configure_surface(gpu, &surface, &mut config, transparent) {
            return Err("Failed to configure egui window surface".into());
        }

        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        crate::ui::theme::install_system_fonts(&ctx);
        let raw_sf = window.scale_factor() as f32;
        let sf = if raw_sf.is_finite() {
            raw_sf.clamp(0.5, 8.0)
        } else {
            1.0
        };
        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(sf),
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
            suboptimal_reconfigured_size: None,
            consecutive_surface_errors: 0,
        })
    }

    pub fn resize(&mut self, gpu: &GpuContext, width: u32, height: u32) {
        if width == 0 || height == 0 || gpu.is_device_lost() {
            return;
        }
        let max_dim = gpu.device.limits().max_texture_dimension_2d.max(1);
        let w = width.clamp(1, max_dim);
        let h = height.clamp(1, max_dim);
        if self.config.width == w && self.config.height == h {
            return;
        }
        self.suboptimal_reconfigured_size = None;
        self.reconfigure_surface(gpu, w, h);
    }

    fn reconfigure_surface(&mut self, gpu: &GpuContext, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 || gpu.is_device_lost() {
            return false;
        }
        let max_dim = gpu.device.limits().max_texture_dimension_2d.max(1);
        self.config.width = width.clamp(1, max_dim);
        self.config.height = height.clamp(1, max_dim);
        safe_configure_surface(gpu, &self.surface, &mut self.config, self.transparent)
    }

    /// Presents a clean transparent frame (useful on Wayland to clear stale surface buffers
    /// before hiding or resizing a transparent window). Returns `true` if a frame was presented.
    pub fn clear_transparent(&mut self, gpu: &GpuContext) -> bool {
        if gpu.is_device_lost() {
            return false;
        }
        let phys = self.window.inner_size();
        if phys.width == 0 || phys.height == 0 {
            return false;
        }
        self.resize(gpu, phys.width, phys.height);
        if self.config.width == 0 || self.config.height == 0 {
            return false;
        }
        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                let cur = self.window.inner_size();
                self.reconfigure_surface(gpu, cur.width, cur.height);
                return false;
            }
            Err(
                e @ (wgpu::SurfaceError::Timeout
                | wgpu::SurfaceError::OutOfMemory
                | wgpu::SurfaceError::Other),
            ) => {
                log::warn!("Egui transparent clear skipped due to surface error ({e:?})");
                return false;
            }
        };
        let suboptimal = frame.suboptimal;
        let tex_size = frame.texture.size();
        let max_dim = gpu.device.limits().max_texture_dimension_2d.max(1);
        if tex_size.width == 0
            || tex_size.height == 0
            || tex_size.width > max_dim
            || tex_size.height > max_dim
        {
            drop(frame);
            let cur = self.window.inner_size();
            self.reconfigure_surface(gpu, cur.width, cur.height);
            return false;
        }
        let size_mismatch =
            tex_size.width != self.config.width || tex_size.height != self.config.height;
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("egui-clear-transparent-encoder"),
            });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui-clear-transparent-pass"),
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
        }
        gpu.queue.submit(Some(encoder.finish()));
        frame.present();
        self.consecutive_surface_errors = 0;
        if should_reconfigure_after_present(
            suboptimal,
            size_mismatch,
            (self.config.width, self.config.height),
            &mut self.suboptimal_reconfigured_size,
        ) {
            let cur = self.window.inner_size();
            self.reconfigure_surface(gpu, cur.width, cur.height);
        }
        true
    }

    pub fn on_window_event(&mut self, event: &winit::event::WindowEvent) -> bool {
        let resp = self.state.on_window_event(&self.window, event);
        if resp.repaint {
            self.window.request_redraw();
        }
        resp.consumed
    }

    pub fn render(&mut self, gpu: &GpuContext, run_ui: impl FnMut(&egui::Context)) {
        let _ = self.render_with_delay(gpu, run_ui);
    }

    /// Renders one egui frame and returns the minimum finite `repaint_delay` requested by egui
    /// (or `None` when idle), enabling exact event-loop repaint scheduling.
    pub fn render_with_delay(
        &mut self,
        gpu: &GpuContext,
        mut run_ui: impl FnMut(&egui::Context),
    ) -> Option<std::time::Duration> {
        if gpu.is_device_lost() {
            return None;
        }
        let phys = self.window.inner_size();
        if phys.width == 0 || phys.height == 0 {
            return None;
        }
        self.resize(gpu, phys.width, phys.height);
        if self.config.width == 0 || self.config.height == 0 {
            return None;
        }
        let raw_input = self.state.take_egui_input(&self.window);
        let full_output = self.ctx.run(raw_input, |ctx| run_ui(ctx));
        self.state
            .handle_platform_output(&self.window, full_output.platform_output);

        let repaint_delay = full_output
            .viewport_output
            .values()
            .map(|v| v.repaint_delay)
            .filter(|&d| d < std::time::Duration::MAX)
            .min();

        let ppp = if full_output.pixels_per_point.is_finite() {
            full_output.pixels_per_point.clamp(0.5, 8.0)
        } else {
            1.0
        };
        let tris = self.ctx.tessellate(full_output.shapes, ppp);
        for (id, delta) in &full_output.textures_delta.set {
            self.renderer
                .update_texture(&gpu.device, &gpu.queue, *id, delta);
        }

        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.consecutive_surface_errors = self.consecutive_surface_errors.saturating_add(1);
                let cur = self.window.inner_size();
                for id in &full_output.textures_delta.free {
                    self.renderer.free_texture(id);
                }
                if cur.width == 0 || cur.height == 0 {
                    return None;
                }
                let ok = self.reconfigure_surface(gpu, cur.width, cur.height);
                let retry = surface_error_retry_delay(self.consecutive_surface_errors, ok);
                return Some(retry);
            }
            Err(
                e @ (wgpu::SurfaceError::Timeout
                | wgpu::SurfaceError::OutOfMemory
                | wgpu::SurfaceError::Other),
            ) => {
                self.consecutive_surface_errors = self.consecutive_surface_errors.saturating_add(1);
                if matches!(e, wgpu::SurfaceError::OutOfMemory) {
                    log::error!("Egui surface out of GPU memory; retrying with backoff");
                } else {
                    log::warn!("Egui surface error ({e:?}); retrying with backoff");
                }
                for id in &full_output.textures_delta.free {
                    self.renderer.free_texture(id);
                }
                let retry = surface_error_retry_delay(self.consecutive_surface_errors, false);
                return Some(repaint_delay.map_or(retry, |d| d.max(retry)));
            }
        };
        let suboptimal = frame.suboptimal;
        let tex_size = frame.texture.size();
        let max_dim = gpu.device.limits().max_texture_dimension_2d.max(1);
        if tex_size.width == 0
            || tex_size.height == 0
            || tex_size.width > max_dim
            || tex_size.height > max_dim
        {
            drop(frame);
            self.consecutive_surface_errors = self.consecutive_surface_errors.saturating_add(1);
            let cur = self.window.inner_size();
            self.reconfigure_surface(gpu, cur.width, cur.height);
            for id in &full_output.textures_delta.free {
                self.renderer.free_texture(id);
            }
            return Some(surface_error_retry_delay(
                self.consecutive_surface_errors,
                false,
            ));
        }
        let size_mismatch =
            tex_size.width != self.config.width || tex_size.height != self.config.height;
        // Always match `ScreenDescriptor` to the actual acquired texture dimensions so
        // `egui-wgpu` scissor rects never exceed the render attachment during rapid resizes.
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [tex_size.width, tex_size.height],
            pixels_per_point: ppp,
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
                r: 0.086,
                g: 0.086,
                b: 0.106,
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
        self.consecutive_surface_errors = 0;
        if should_reconfigure_after_present(
            suboptimal,
            size_mismatch,
            (self.config.width, self.config.height),
            &mut self.suboptimal_reconfigured_size,
        ) {
            let cur = self.window.inner_size();
            self.reconfigure_surface(gpu, cur.width, cur.height);
        }

        for id in &full_output.textures_delta.free {
            self.renderer.free_texture(id);
        }

        repaint_delay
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
    screen_size: [f32; 2],
    now: Instant,
) {
    let [screen_w, screen_h] = screen_size;
    let (base_x, base_y, w, h) = strip.layout_rect(screen_w, screen_h);
    let (dx, dy, strip_rot, strip_alpha) = strip.strip_transform(now);
    if !base_x.is_finite()
        || !base_y.is_finite()
        || !w.is_finite()
        || !h.is_finite()
        || !dx.is_finite()
        || !dy.is_finite()
        || !strip_rot.is_finite()
        || !strip_alpha.is_finite()
        || w <= 0.0
        || h <= 0.0
        || strip_alpha <= 0.005
    {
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

    // 1. Silky-smooth feathered SDF drop shadows (zero stepped polygon edges).
    push_rounded_rect_xform(
        color_out,
        [x - 2.0, y + 8.0, w + 4.0, h + 4.0],
        18.0,
        [0.0, 0.0, 0.0, 0.34 * strip_alpha],
        14.0,
        &xform,
    );
    push_rounded_rect_xform(
        color_out,
        [x, y + 3.0, w, h],
        16.0,
        [0.0, 0.0, 0.0, 0.28 * strip_alpha],
        5.0,
        &xform,
    );

    // 2. Crisp phase-aware outer hairline border + dark-glass typewriter ribbon body.
    let born_age = now.saturating_duration_since(strip.created_at).as_secs_f32();
    let phase_age = now
        .saturating_duration_since(strip.phase_started_at)
        .as_secs_f32();
    let hairline_col = match strip.phase {
        StripPhase::Typing => {
            if strip.glyphs.is_empty() {
                // Armed/Empty: gently breathing accent border.
                let pulse = 0.30 + 0.22 * ((born_age * 4.5).sin() * 0.5 + 0.5);
                [accent[0], accent[1], accent[2], pulse * strip_alpha]
            } else {
                [accent[0], accent[1], accent[2], 0.40 * strip_alpha]
            }
        }
        StripPhase::Holding => [1.0, 0.98, 0.94, 0.18 * strip_alpha],
        StripPhase::Pinned => {
            // 280ms crisp gold lock-in flash on Shift+Enter!
            let flash = if phase_age < 0.28 {
                let u = 1.0 - phase_age / 0.28;
                0.44 + 0.52 * u * u
            } else {
                0.44
            };
            [0.98, 0.78, 0.28, flash * strip_alpha]
        }
        StripPhase::Exiting => [1.0, 0.98, 0.94, 0.16 * strip_alpha],
    };
    push_rounded_rect_xform(
        color_out,
        [x - 1.6, y - 1.6, w + 3.2, h + 3.2],
        17.5,
        hairline_col,
        0.0,
        &xform,
    );
    push_rounded_rect_xform(
        color_out,
        [x, y, w, h],
        16.0,
        [0.075, 0.075, 0.105, 0.93 * strip_alpha],
        0.0,
        &xform,
    );

    // 3. Subtle top sheen line for tactile depth.
    push_quad_xform(
        color_out,
        [x + 16.0, y + 1.2, (w - 32.0).max(0.0), 1.5],
        [1.0, 1.0, 1.0, 0.10 * strip_alpha],
        &xform,
    );

    // 4. Left-edge mechanical accent bar (full when Typing/Pinned, slightly dimmed when Holding).
    let bar_alpha = match strip.phase {
        StripPhase::Holding if !strip.hovered => 0.58,
        _ => 0.95,
    };
    push_rounded_rect_xform(
        color_out,
        [x + 10.0, y + 14.0, 5.0, (h - 28.0).max(10.0)],
        2.5,
        [accent[0], accent[1], accent[2], bar_alpha * strip_alpha],
        0.0,
        &xform,
    );

    // 5. Bottom countdown fuse bar during Holding phase (shifts to pulsing amber in final 1.2s).
    if strip.phase == StripPhase::Holding {
        let rem = strip.hold_remaining();
        let rem_secs = strip.hold_remaining_secs();
        let fuse_w = ((w - 32.0) * rem).max(0.0);
        if fuse_w > 1.0 {
            let fuse_col = if strip.hovered {
                [accent[0], accent[1], accent[2], 0.92 * strip_alpha]
            } else if rem_secs <= 1.2 {
                let warn_pulse =
                    0.55 + 0.45 * ((rem_secs * std::f32::consts::TAU * 6.0).sin() * 0.5 + 0.5);
                [0.99, 0.68, 0.20, warn_pulse * strip_alpha]
            } else {
                [accent[0], accent[1], accent[2], 0.72 * strip_alpha]
            };
            push_rounded_rect_xform(
                color_out,
                [x + 16.0, y + h - 4.5, fuse_w, 3.0],
                1.5,
                fuse_col,
                0.0,
                &xform,
            );
        }
    }

    // 5b. Crisp geometric padlock badge at top-right when Locked (Pinned), plus lock-in ring!
    if strip.phase == StripPhase::Pinned {
        let lock_cx = x + w - 16.0;
        let lock_cy = y + 16.0;
        let gold = [0.98, 0.78, 0.28, 0.86 * strip_alpha];
        // Shackle ring (upper half sits above padlock body).
        let shackle_p = xform(lock_cx, lock_cy - 3.0);
        push_ring(color_out, shackle_p[0], shackle_p[1], 3.4, 1.5, gold);
        // Solid padlock body.
        push_rounded_rect_xform(
            color_out,
            [lock_cx - 5.2, lock_cy - 2.0, 10.4, 8.2],
            2.0,
            gold,
            0.0,
            &xform,
        );
        // Keyhole dot.
        let kh = xform(lock_cx, lock_cy + 2.0);
        push_disc(
            color_out,
            kh[0],
            kh[1],
            1.3,
            [0.08, 0.08, 0.11, 0.92 * strip_alpha],
            0.0,
        );
        // 280ms expanding gold lock-in ring on Shift+Enter!
        if phase_age < 0.28 {
            let u = phase_age / 0.28;
            let lp = xform(lock_cx, lock_cy + 1.0);
            push_ring(
                color_out,
                lp[0],
                lp[1],
                6.0 + u * 20.0,
                2.2 * (1.0 - 0.5 * u),
                [0.98, 0.78, 0.28, (1.0 - u).powi(2) * 0.78 * strip_alpha],
            );
        }
    }

    // 6. Per-glyph impact shockwaves, flash halos & stamped characters.
    let font_px = strip.font_size_px();
    let cell_adv = strip.cell_advance_px();
    let pad_x = strip.pad_x();
    let pad_y = strip.pad_y();
    let ascent = atlas.ascent_for(font_px);
    let baseline_y = y + pad_y + ascent + 2.0 * strip.font_scale;
    let text_start_x = x + pad_x;
    let sf = atlas.scale_factor;
    let snap_px = |v: f32| (v * sf).round() / sf;

    // 5c. Selection highlight pill behind all glyphs when Cmd+A / Ctrl+A is active.
    if strip.selected_all && strip.phase == StripPhase::Typing && !strip.glyphs.is_empty() {
        let sel_w = strip.visual_cell_units() * cell_adv + 10.0 * strip.font_scale;
        let sel_x = text_start_x - 5.0 * strip.font_scale;
        let sel_y = y + pad_y - 1.0 * strip.font_scale;
        let sel_h = font_px + 4.0 * strip.font_scale;
        push_rounded_rect_xform(
            color_out,
            [sel_x, sel_y, sel_w, sel_h],
            7.0 * strip.font_scale,
            [accent[0], accent[1], accent[2], 0.36 * strip_alpha],
            0.0,
            &xform,
        );
    }

    let mut running_glyph_x = 0.0_f32;
    for (idx, g) in strip.glyphs.iter().enumerate() {
        let cell_units = char_cell_width(g.ch);
        let glyph_x = running_glyph_x;
        running_glyph_x += cell_units * cell_adv;

        let (gx_off, gy_off, g_scale, g_rot, flash, shock_u, g_alpha) =
            strip.glyph_transform(idx, now);
        let total_alpha = g_alpha * strip_alpha;
        if total_alpha <= 0.005 {
            continue;
        }

        let cell_w = if cell_units > 0.0 {
            cell_units * cell_adv
        } else {
            cell_adv
        };
        let cell_left = if cell_units > 0.0 {
            text_start_x + glyph_x
        } else {
            // Combining/zero-width mark overlays the preceding base cell.
            text_start_x + (glyph_x - cell_adv).max(0.0)
        };
        let cell_cx = cell_left + 0.5 * cell_w + gx_off;
        let cell_cy = y + pad_y + font_px * 0.5 + gy_off;

        // Expanding mechanical shockwave ring + impact flash halo on freshly struck glyph!
        if shock_u < 0.99 && !g.ch.is_whitespace() {
            let p = xform(cell_cx, cell_cy);
            let ring_r = (12.0 + shock_u * 30.0) * strip.font_scale;
            let ring_a = (1.0 - shock_u).powi(2) * 0.45 * strip_alpha;
            push_ring(
                color_out,
                p[0],
                p[1],
                ring_r,
                2.4 * (1.0 - shock_u * 0.5),
                [accent[0], accent[1], accent[2], ring_a],
            );
        }
        if flash > 0.01 && !g.ch.is_whitespace() {
            let p = xform(cell_cx, cell_cy);
            let r = (18.0 + (1.0 - flash) * 20.0) * strip.font_scale;
            push_disc(
                color_out,
                p[0],
                p[1],
                r,
                [accent[0], accent[1], accent[2], flash * 0.36 * strip_alpha],
                2.0,
            );
            push_disc(
                color_out,
                p[0],
                p[1],
                r * 0.48,
                [1.0, 0.98, 0.92, flash * 0.48 * strip_alpha],
                1.2,
            );
        }

        let cached = atlas.get_or_rasterize(gpu, g.ch, font_px);
        if cached.empty {
            continue;
        }

        // Center each glyph cleanly inside its cell (1x narrow, 2x wide, 0x combining mark),
        // snapping stationary glyphs to physical pixels.
        let center_adjust = (cell_w - cached.advance) * 0.5;
        let pen_x = cell_left + center_adjust + gx_off;
        let pen_y = baseline_y + gy_off;
        let stationary =
            strip_rot.abs() < 1e-4 && g_rot.abs() < 1e-4 && (g_scale - 1.0).abs() < 1e-3;
        let left = if stationary {
            snap_px(pen_x + cached.min_x)
        } else {
            pen_x + cached.min_x
        };
        let top = if stationary {
            snap_px(pen_y + cached.min_y)
        } else {
            pen_y + cached.min_y
        };
        let right = left + cached.w;
        let bottom = top + cached.h;

        let gcx = (left + right) * 0.5;
        let gcy = (top + bottom) * 0.5;
        let (sin_g, cos_g) = g_rot.sin_cos();

        let map_corner = |px: f32, py: f32, shadow_dx: f32, shadow_dy: f32| -> [f32; 2] {
            if stationary {
                return [px + shadow_dx, py + shadow_dy];
            }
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
        if !sp.x.is_finite() || !sp.y.is_finite() || !sp.size.is_finite() || !sp.lifetime.is_finite()
        {
            continue;
        }
        let age = now.saturating_duration_since(sp.born_at).as_secs_f32();
        let u = (age / sp.lifetime.max(1e-4)).clamp(0.0, 1.0);
        let a = (1.0 - u) * (1.0 - u) * sp.color[3] * strip_alpha;
        if a.is_finite() && a > 0.01 && sp.size > 0.0 {
            let p = xform(x + sp.x, y + sp.y);
            push_disc(
                color_out,
                p[0],
                p[1],
                sp.size * (1.0 - 0.45 * u),
                [sp.color[0], sp.color[1], sp.color[2], a],
                0.5,
            );
        }
    }

    // 8. Chunky mechanical hammer caret + Armed ping + Typing-only micro-hint.
    if strip.phase == StripPhase::Typing {
        let since_flash = now
            .saturating_duration_since(strip.caret_flash_at)
            .as_secs_f32();
        let blink = if since_flash < 0.35 {
            1.0
        } else {
            0.42 + 0.58 * ((since_flash * 5.2).cos() * 0.5 + 0.5)
        };
        let cx_pos = text_start_x + strip.caret_x + 4.0 * strip.font_scale;
        let cy_pos = y + pad_y + 2.0 * strip.font_scale;
        let ch_h = (font_px - 4.0 * strip.font_scale).max(12.0);

        // Armed/Empty: soft caret halo + one-shot expanding ping ring on right-click open.
        if strip.glyphs.is_empty() {
            let hp = xform(cx_pos + 2.2, cy_pos + ch_h * 0.5);
            push_disc(
                color_out,
                hp[0],
                hp[1],
                18.0,
                [accent[0], accent[1], accent[2], 0.16 * blink * strip_alpha],
                2.0,
            );
            if born_age < 0.24 {
                let u = born_age / 0.24;
                push_ring(
                    color_out,
                    hp[0],
                    hp[1],
                    4.0 + u * 26.0,
                    2.4 * (1.0 - 0.5 * u),
                    [accent[0], accent[1], accent[2], (1.0 - u).powi(2) * 0.65],
                );
            }
        }

        if !strip.selected_all {
            push_rounded_rect_xform(
                color_out,
                [cx_pos, cy_pos, 4.5, ch_h],
                2.0,
                [accent[0], accent[1], accent[2], blink * strip_alpha],
                0.0,
                &xform,
            );
        }

        // Ultra-subtle typing-only micro-hint pill underneath (flips above if near bottom edge).
        if !strip.glyphs.is_empty() {
            let hint = "ENTER hold  |  SHIFT+ENTER lock";
            let h_adv = CELL_ADVANCE_PX * (HINT_FONT_SIZE_PX / FONT_SIZE_PX);
            let pill_w = hint.len() as f32 * h_adv + 20.0;
            let pill_h = 20.0;
            let pill_x = (x + 4.0)
                .min((screen_w - pill_w - 4.0).max(4.0))
                .max(4.0);
            let pill_y = if y + h + 6.0 + pill_h > screen_h - 4.0 && y - pill_h - 6.0 >= 4.0 {
                y - pill_h - 6.0
            } else {
                y + h + 6.0
            };
            push_rounded_rect_xform(
                color_out,
                [pill_x, pill_y, pill_w, pill_h],
                7.0,
                [0.075, 0.075, 0.105, 0.72 * strip_alpha],
                0.0,
                &xform,
            );
            let h_col = [0.92, 0.90, 0.86, 0.68 * strip_alpha];
            let h_base_y = pill_y + 4.0 + atlas.hint_ascent_logical;
            let hint_stationary = strip_rot.abs() < 1e-4;
            for (i, ch) in hint.chars().enumerate() {
                let cached = atlas.get_or_rasterize(gpu, ch, HINT_FONT_SIZE_PX);
                if cached.empty {
                    continue;
                }
                let px = pill_x + 10.0 + i as f32 * h_adv;
                let left = if hint_stationary {
                    snap_px(px + cached.min_x)
                } else {
                    px + cached.min_x
                };
                let top = if hint_stationary {
                    snap_px(h_base_y + cached.min_y)
                } else {
                    h_base_y + cached.min_y
                };
                let right = left + cached.w;
                let bottom = top + cached.h;
                push_glyph_quad(
                    glyph_out,
                    if hint_stationary {
                        [
                            [left, top],
                            [right, top],
                            [right, bottom],
                            [left, bottom],
                        ]
                    } else {
                        [
                            xform(left, top),
                            xform(right, top),
                            xform(right, bottom),
                            xform(left, bottom),
                        ]
                    },
                    cached,
                    h_col,
                );
            }
        }
    }
}

fn push_ring(
    out: &mut Vec<ColorVertex>,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    color: [f32; 4],
) {
    if !cx.is_finite()
        || !cy.is_finite()
        || !radius.is_finite()
        || !thickness.is_finite()
        || radius <= 0.0
        || thickness <= 0.0
    {
        return;
    }
    let half_t = thickness * 0.5;
    let ext = radius + half_t + 2.0;
    let sdf = [2.0, half_t, 0.0, 0.0];
    let v0 = ColorVertex { pos: [cx - ext, cy - ext], color, aa: [-ext, -ext, radius, 0.0], sdf };
    let v1 = ColorVertex { pos: [cx + ext, cy - ext], color, aa: [ext, -ext, radius, 0.0], sdf };
    let v2 = ColorVertex { pos: [cx + ext, cy + ext], color, aa: [ext, ext, radius, 0.0], sdf };
    let v3 = ColorVertex { pos: [cx - ext, cy + ext], color, aa: [-ext, ext, radius, 0.0], sdf };
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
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
    rect: [f32; 4],
    color: [f32; 4],
    xform: &impl Fn(f32, f32) -> [f32; 2],
) {
    push_rounded_rect_xform(out, rect, 0.0, color, 0.0, xform);
}

fn push_rounded_rect_xform(
    out: &mut Vec<ColorVertex>,
    rect: [f32; 4],
    radius: f32,
    color: [f32; 4],
    extra_feather: f32,
    xform: &impl Fn(f32, f32) -> [f32; 2],
) {
    let [x, y, w, h] = rect;
    if !x.is_finite()
        || !y.is_finite()
        || !w.is_finite()
        || !h.is_finite()
        || w <= 0.0
        || h <= 0.0
    {
        return;
    }
    let extra_feather = if extra_feather.is_finite() {
        extra_feather.max(0.0)
    } else {
        0.0
    };
    let hw = w * 0.5;
    let hh = h * 0.5;
    let r = if radius.is_finite() {
        radius.min(hw).min(hh).max(0.0)
    } else {
        0.0
    };
    let pad = 1.5 + extra_feather;
    let ex = hw + pad;
    let ey = hh + pad;
    let cx = x + hw;
    let cy = y + hh;
    let sdf = [3.0, hh, r, 0.0];
    let tl = ColorVertex {
        pos: xform(cx - ex, cy - ey),
        color,
        aa: [-ex, -ey, hw, extra_feather],
        sdf,
    };
    let tr = ColorVertex {
        pos: xform(cx + ex, cy - ey),
        color,
        aa: [ex, -ey, hw, extra_feather],
        sdf,
    };
    let br = ColorVertex {
        pos: xform(cx + ex, cy + ey),
        color,
        aa: [ex, ey, hw, extra_feather],
        sdf,
    };
    let bl = ColorVertex {
        pos: xform(cx - ex, cy + ey),
        color,
        aa: [-ex, ey, hw, extra_feather],
        sdf,
    };
    out.extend_from_slice(&[tl, tr, br, tl, br, bl]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pointer_style::HandMetrics;
    use image::RgbaImage;
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    type SharedTestGpu = Mutex<Option<(wgpu::Device, wgpu::Queue)>>;

    fn with_test_gpu_device<F: FnOnce(&wgpu::Device, &wgpu::Queue)>(f: F) {
        static GPU: OnceLock<SharedTestGpu> = OnceLock::new();
        let mutex = GPU.get_or_init(|| {
            let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends: wgpu::Backends::all(),
                ..Default::default()
            });
            let pair = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: false,
            }))
            .and_then(|adapter| {
                pollster::block_on(adapter.request_device(
                    &wgpu::DeviceDescriptor {
                        label: Some("shader-test-device"),
                        required_features: wgpu::Features::empty(),
                        required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                            .using_resolution(adapter.limits()),
                        memory_hints: wgpu::MemoryHints::MemoryUsage,
                    },
                    None,
                ))
                .ok()
            });
            Mutex::new(pair)
        });
        let guard = mutex.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((ref device, ref queue)) = *guard {
            f(device, queue);
        }
    }

    #[test]
    fn overlay_wgsl_compiles_without_validation_errors() {
        with_test_gpu_device(|device, _queue| {
            device.push_error_scope(wgpu::ErrorFilter::Validation);
            let _module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("overlay-shader-test"),
                source: wgpu::ShaderSource::Wgsl(OVERLAY_WGSL.into()),
            });
            let err = pollster::block_on(device.pop_error_scope());
            assert!(err.is_none(), "WGSL validation error: {err:?}");
        });
    }

    #[test]
    fn uniforms_layout_matches_wgsl_alignment() {
        assert_eq!(std::mem::size_of::<Uniforms>(), 64);
        assert_eq!(std::mem::size_of::<Uniforms>() % 16, 0);
        assert_eq!(std::mem::size_of::<ColorVertex>(), 56);
        assert_eq!(std::mem::size_of::<TexVertex>(), 32);
        assert_eq!(std::mem::size_of::<GlyphVertex>(), 32);
    }

    #[test]
    fn srgb_linear_round_trip_exact_and_monotonic() {
        let mut prev = -1.0f32;
        for v in 0u8..=255 {
            let lin = srgb_u8_to_linear(v);
            assert!(lin >= prev, "srgb_u8_to_linear must be monotonic at {v}");
            assert!((0.0..=1.0).contains(&lin));
            prev = lin;
            let back = linear_to_srgb_u8(lin);
            assert_eq!(back, v, "round-trip mismatch for sRGB u8 {v}");
        }
    }

    #[test]
    fn polyline_90_degree_corner_has_exact_perpendicular_aa() {
        let mut out = Vec::new();
        let mut scratch = TessScratch {
            smoothed: vec![
                Point::new(0.0, 0.0),
                Point::new(100.0, 0.0),
                Point::new(100.0, 100.0),
            ],
            ..Default::default()
        };
        let radius = 10.0;
        let outer_r = radius + 1.5;
        tessellate_polyline_scratch(&mut out, &mut scratch, (0.0, 0.0), radius, [1.0; 4], 0.0);

        // Two ribbon segments (12 verts) + two 12-segment half-disc caps (72 verts) = 84 verts.
        assert_eq!(out.len(), 12 + 2 * 12 * 3);
        // At the 90-degree corner (vertex index 1 of clean), `aa.x` must equal `outer_r`,
        // NOT `outer_r * sqrt(2)`, so the corner never pinches inward.
        let corner_right = out[2];
        let corner_left = out[5];
        assert!(
            (corner_right.aa[0] - outer_r).abs() < 1e-3,
            "expected corner aa.x == {outer_r}, got {}",
            corner_right.aa[0]
        );
        assert!(
            (corner_left.aa[0] + outer_r).abs() < 1e-3,
            "expected corner aa.x == -{outer_r}, got {}",
            corner_left.aa[0]
        );
    }

    #[test]
    fn polyline_handles_edge_cases_and_non_finite_points() {
        let mut out = Vec::new();
        let mut scratch = TessScratch::default();

        // Empty
        tessellate_polyline_scratch(&mut out, &mut scratch, (0.0, 0.0), 5.0, [1.0; 4], 0.0);
        assert!(out.is_empty());

        // Non-positive or NaN radius
        scratch.smoothed = vec![Point::new(0.0, 0.0), Point::new(20.0, 0.0)];
        tessellate_polyline_scratch(&mut out, &mut scratch, (0.0, 0.0), 0.0, [1.0; 4], 0.0);
        tessellate_polyline_scratch(&mut out, &mut scratch, (0.0, 0.0), -2.0, [1.0; 4], 0.0);
        tessellate_polyline_scratch(&mut out, &mut scratch, (0.0, 0.0), f32::NAN, [1.0; 4], 0.0);
        assert!(out.is_empty());

        // Single valid point surrounded by NaN/Inf -> single disc quad (6 vertices)
        scratch.smoothed = vec![
            Point::new(f32::NAN, 0.0),
            Point::new(50.0, 60.0),
            Point::new(f32::INFINITY, 10.0),
        ];
        tessellate_polyline_scratch(&mut out, &mut scratch, (0.0, 0.0), 6.0, [1.0; 4], 0.0);
        assert_eq!(out.len(), 6);
        assert!(out
            .iter()
            .all(|v| v.pos[0].is_finite() && v.pos[1].is_finite()));

        // Sharp 180-degree reversal (hairpin) must stay finite and bounded
        out.clear();
        scratch.smoothed = vec![
            Point::new(0.0, 0.0),
            Point::new(50.0, 0.0),
            Point::new(0.0, 0.01),
        ];
        tessellate_polyline_scratch(&mut out, &mut scratch, (0.0, 0.0), 8.0, [1.0; 4], 0.0);
        assert!(!out.is_empty());
        assert!(out
            .iter()
            .all(|v| v.pos[0].is_finite() && v.pos[1].is_finite() && v.pos[0].abs() < 200.0));
    }

    #[test]
    fn tessellate_ink_orders_highlighters_under_pen_and_handles_arrows_and_hover() {
        let now = Instant::now();
        let mut ink = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        // Pen stroke added first
        let pen = InkStroke::straight_line(
            Point::new(10.0, 10.0),
            Point::new(120.0, 10.0),
            [1.0, 0.0, 0.0, 1.0],
            6.0,
            true,
            false,
        );
        // Highlighter added second
        let hl = InkStroke::straight_line(
            Point::new(10.0, 30.0),
            Point::new(120.0, 30.0),
            [1.0, 1.0, 0.0, 0.4],
            20.0,
            false,
            true,
        );
        ink.strokes.push(pen);
        ink.strokes.push(hl);

        let mut out = Vec::new();
        let mut scratch = TessScratch::default();
        tessellate_ink(&mut out, &mut scratch, &ink, now, None);
        assert!(!out.is_empty());
        // First vertex must belong to the yellow highlighter (Pass 0), not red pen (Pass 1)
        assert!((out[0].color[1] - 1.0).abs() < 1e-4);
        assert!(out[0].color[3] < 0.5);
        // Last vertex must belong to the red arrow pen (Pass 1)
        let last = out.last().unwrap();
        assert!((last.color[0] - 1.0).abs() < 1e-4 && last.color[1] < 0.1);

        // Hovering stroke 0 adds coral delete-halo geometry
        let base_count = out.len();
        out.clear();
        tessellate_ink(&mut out, &mut scratch, &ink, now, Some(0));
        assert!(out.len() > base_count);

        // Expired stroke produces zero vertices
        let mut expired_ink = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        let mut s = InkStroke::straight_line(
            Point::new(0.0, 0.0),
            Point::new(50.0, 0.0),
            [1.0, 0.0, 0.0, 1.0],
            4.0,
            false,
            false,
        );
        s.finished_at = Some(now - Duration::from_secs(10));
        s.fade_delay = Some(Duration::from_secs(1));
        expired_ink.strokes.push(s);
        out.clear();
        tessellate_ink(&mut out, &mut scratch, &expired_ink, now, None);
        assert!(out.is_empty());
    }

    #[test]
    fn primitive_helpers_guard_degenerate_inputs() {
        let mut out = Vec::new();
        let id = |x: f32, y: f32| [x, y];

        // Zero / negative / NaN rounded rect emits nothing
        push_rounded_rect_xform(&mut out, [0.0, 0.0, 0.0, 10.0], 2.0, [1.0; 4], 0.0, &id);
        push_rounded_rect_xform(&mut out, [0.0, 0.0, 10.0, -5.0], 2.0, [1.0; 4], 0.0, &id);
        push_rounded_rect_xform(&mut out, [0.0, 0.0, f32::NAN, 10.0], 2.0, [1.0; 4], 0.0, &id);
        assert!(out.is_empty());

        // Valid rounded rect emits 6 vertices with mode 3
        push_rounded_rect_xform(&mut out, [10.0, 20.0, 40.0, 20.0], 4.0, [1.0; 4], -1.0, &id);
        assert_eq!(out.len(), 6);
        assert_eq!(out[0].sdf[0], 3.0);
        assert_eq!(out[0].aa[3], 0.0); // negative feather clamped to 0

        // Half disc with segments = 0 must clamp to >= 2 and never divide by zero
        out.clear();
        push_half_disc(&mut out, [10.0, 10.0], 5.0, 0.0, [1.0; 4], 0, 0.0);
        assert_eq!(out.len(), 6);
        assert!(out.iter().all(|v| v.pos[0].is_finite() && v.pos[1].is_finite()));

        // Eraser, hold indicator, laser emit clean finite geometry
        out.clear();
        tessellate_eraser_cursor(&mut out, [100.0, 100.0], 22.0);
        assert_eq!(out.len(), 24);
        tessellate_hold_indicator(&mut out, 1440.0);
        assert_eq!(out.len(), 36);
        let laser = LaserPose {
            x: 200.0,
            y: 300.0,
            radius: 7.0,
            core_radius: 3.0,
            glow_radius: 14.0,
        };
        tessellate_laser(&mut out, &laser);
        assert_eq!(out.len(), 60);
    }

    #[test]
    fn build_hand_quads_sets_rod_clip_and_guards_zero_lengths() {
        with_test_gpu_device(|device, _queue| {
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("test-tex-layout"),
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
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("dummy"),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("dummy-bg"),
            layout: &tex_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &tex.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let cached = CachedHandTexture {
            bind_group,
            src_w: 100,
            src_h: 200,
            padded_w: 104,
            padded_h: 204,
            last_used_frame: 1,
        };
        let asset = HandAsset {
            rgba: RgbaImage::new(100, 200),
            metrics: HandMetrics {
                aspect: 0.5,
                hand_top: 0.05,
                tip: 0.06,
                wrist: 0.40,
                rod_end: 0.80,
                tip_x: 0.5,
                rod_x: 0.5,
                hand_min_x: 0.2,
                hand_max_x: 0.8,
            },
        };
        let pose = HandPose {
            grip_x: 400.0,
            grip_y: 800.0,
            rotation: 0.2,
            width: 120.0,
            rod_len: 300.0,
            hand_len: 140.0,
            anchor_x_frac: 0.5,
            shadow_offset_x: 10.0,
            shadow_offset_y: 16.0,
            shadow_radius: 12.0,
            shadow_opacity: 0.28,
            press_amount: 0.0,
        };

        let mut out = Vec::new();
        build_hand_quads(&mut out, &pose, &asset, &cached);
        // 2 shadow quads + 2 main quads = 4 quads = 24 vertices
        assert_eq!(out.len(), 24);
        let expected_v_rod_end = (HAND_TEX_PAD as f32 + 0.80 * 200.0) / 204.0;
        assert_eq!(out[0].params[0], 1.0);
        assert!(
            (out[0].params[3] - expected_v_rod_end).abs() < 1e-5,
            "shadow params.w should clip at v_rod_end"
        );

        // Zero rod_len skips rod quads (only shadow hand + main hand = 12 verts)
        out.clear();
        let no_rod = HandPose {
            rod_len: 0.0,
            ..pose
        };
        build_hand_quads(&mut out, &no_rod, &asset, &cached);
        assert_eq!(out.len(), 12);

        // Zero width emits nothing
        out.clear();
        let zero_w = HandPose {
            width: 0.0,
            ..pose
        };
        build_hand_quads(&mut out, &zero_w, &asset, &cached);
        assert!(out.is_empty());

        // Non-finite grip/rotation/anchor emits nothing
        let nan_grip = HandPose {
            grip_x: f32::NAN,
            ..pose
        };
        build_hand_quads(&mut out, &nan_grip, &asset, &cached);
        let nan_rot = HandPose {
            rotation: f32::INFINITY,
            ..pose
        };
        build_hand_quads(&mut out, &nan_rot, &asset, &cached);
        assert!(out.is_empty());

        // Non-finite shadow offset skips shadow cleanly while still drawing rod + hand (12 verts)
        let nan_shadow = HandPose {
            shadow_offset_x: f32::NAN,
            ..pose
        };
        build_hand_quads(&mut out, &nan_shadow, &asset, &cached);
        assert_eq!(out.len(), 12);
        assert!(out
            .iter()
            .all(|v| v.pos[0].is_finite() && v.pos[1].is_finite() && v.uv[0].is_finite() && v.uv[1].is_finite()));
        });
    }

    #[test]
    fn hairpin_polyline_emits_round_outer_cap() {
        let mut out_90 = Vec::new();
        let mut scratch = TessScratch {
            smoothed: vec![
                Point::new(0.0, 0.0),
                Point::new(100.0, 0.0),
                Point::new(100.0, 100.0),
            ],
            ..Default::default()
        };
        tessellate_polyline_scratch(&mut out_90, &mut scratch, (0.0, 0.0), 10.0, [1.0; 4], 0.0);

        // Sharp ~150-degree hairpin bend (true_dot < 0.55) must add a 10-segment half-disc cap (30 verts).
        let mut out_hairpin = Vec::new();
        scratch.smoothed = vec![
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(15.0, 20.0),
        ];
        tessellate_polyline_scratch(
            &mut out_hairpin,
            &mut scratch,
            (0.0, 0.0),
            10.0,
            [1.0; 4],
            0.0,
        );
        assert_eq!(out_hairpin.len(), out_90.len() + 10 * 3);
        assert!(out_hairpin
            .iter()
            .all(|v| v.pos[0].is_finite() && v.pos[1].is_finite()));
    }

    #[test]
    fn vb_shrink_policy_grows_holds_and_reclaims_vram() {
        let mut low = 0u32;
        let mut peak = 0usize;

        // Initial grow respects VB_MIN_CAPACITY.
        assert_eq!(
            compute_vb_target_capacity(100, 0, &mut low, &mut peak),
            Some(VB_MIN_CAPACITY)
        );
        // Below VB_SHRINK_THRESHOLD, never shrinks even after many idle frames.
        for _ in 0..(VB_LOW_USAGE_FRAMES + 10) {
            assert_eq!(
                compute_vb_target_capacity(0, VB_SHRINK_THRESHOLD, &mut low, &mut peak),
                None
            );
        }

        // Spike to 65536 vertices.
        let mut cap = compute_vb_target_capacity(40_000, 512, &mut low, &mut peak).unwrap();
        assert_eq!(cap, 65_536);

        // Low usage for 100 frames, then a spike > cap/4 resets the shrink counter.
        for _ in 0..100 {
            assert_eq!(compute_vb_target_capacity(1000, cap, &mut low, &mut peak), None);
        }
        assert_eq!(low, 100);
        assert_eq!(compute_vb_target_capacity(20_000, cap, &mut low, &mut peak), None);
        assert_eq!(low, 0);

        // Sustained low usage (peak = 1200) triggers shrink on frame VB_LOW_USAGE_FRAMES.
        for _ in 0..(VB_LOW_USAGE_FRAMES - 1) {
            assert_eq!(compute_vb_target_capacity(1200, cap, &mut low, &mut peak), None);
        }
        let shrunk = compute_vb_target_capacity(800, cap, &mut low, &mut peak);
        assert_eq!(shrunk, Some(4096));
        cap = 65_536;

        // Sustained zero usage releases the GPU buffer entirely (Some(0)).
        for _ in 0..(VB_LOW_USAGE_FRAMES - 1) {
            assert_eq!(compute_vb_target_capacity(0, cap, &mut low, &mut peak), None);
        }
        assert_eq!(compute_vb_target_capacity(0, cap, &mut low, &mut peak), Some(0));
    }

    #[test]
    fn ink_cache_hits_and_invalidates_on_geometry_hover_and_fade() {
        let now = Instant::now();
        let mut ink = InkCanvas::new([0.5, 0.3, 0.9, 1.0]);
        let mut s = InkStroke::straight_line(
            Point::new(10.0, 20.0),
            Point::new(200.0, 80.0),
            [0.5, 0.3, 0.9, 1.0],
            6.0,
            false,
            false,
        );
        s.finished_at = Some(now);
        s.fade_delay = Some(Duration::from_secs(2));
        ink.strokes.push(s);

        let mut cache = InkTessCache::default();
        let mut scratch = TessScratch::default();
        let mut out1 = Vec::new();
        let mut out2 = Vec::new();

        // First call: miss
        cache.emit_into(&mut out1, &mut scratch, &ink, now, None, ([1440.0, 900.0], 2.0));
        assert_eq!(cache.misses, 1);
        assert_eq!(cache.hits, 0);

        // Second call within pre-fade hold window: hit, identical vertex count
        cache.emit_into(
            &mut out2,
            &mut scratch,
            &ink,
            now + Duration::from_millis(500),
            None,
            ([1440.0, 900.0], 2.0),
        );
        assert_eq!(cache.hits, 1);
        assert_eq!(out1.len(), out2.len());

        // Hover index change invalidates cache
        out2.clear();
        cache.emit_into(
            &mut out2,
            &mut scratch,
            &ink,
            now + Duration::from_millis(500),
            Some(0),
            ([1440.0, 900.0], 2.0),
        );
        assert_eq!(cache.misses, 2);
        assert!(out2.len() > out1.len());

        // Advancing time into active fade invalidates cache
        out2.clear();
        cache.emit_into(
            &mut out2,
            &mut scratch,
            &ink,
            now + Duration::from_millis(2300),
            Some(0),
            ([1440.0, 900.0], 2.0),
        );
        assert_eq!(cache.misses, 3);

        // Point mutation invalidates cache
        ink.strokes[0].points[1].x = 240.0;
        out2.clear();
        cache.emit_into(
            &mut out2,
            &mut scratch,
            &ink,
            now + Duration::from_millis(2300),
            Some(0),
            ([1440.0, 900.0], 2.0),
        );
        assert_eq!(cache.misses, 4);

        // Clearing ink resets cached vertices cleanly
        ink.clear();
        out2.clear();
        cache.emit_into(&mut out2, &mut scratch, &ink, now, None, ([1440.0, 900.0], 2.0));
        assert!(out2.is_empty());
        assert!(cache.vertices.is_empty());
        assert!(cache.fingerprint.is_none());
    }

    #[test]
    fn primitive_helpers_reject_nan_inf_and_negative_geometry() {
        let mut out = Vec::new();
        let id = |x: f32, y: f32| [x, y];

        // Non-finite positions / radii / thicknesses emit nothing
        push_disc(&mut out, f32::NAN, 10.0, 5.0, [1.0; 4], 0.0);
        push_disc(&mut out, 10.0, 10.0, -2.0, [1.0; 4], 0.0);
        push_ring(&mut out, 10.0, f32::INFINITY, 10.0, 2.0, [1.0; 4]);
        push_ring(&mut out, 10.0, 10.0, 0.0, 2.0, [1.0; 4]);
        push_ring(&mut out, 10.0, 10.0, 10.0, -1.0, [1.0; 4]);
        push_dashed_ring(&mut out, [f32::NAN, 0.0], 10.0, 2.0, [1.0; 4], 8, 0.5);
        push_dashed_ring(&mut out, [10.0, 10.0], -5.0, 2.0, [1.0; 4], 8, 0.5);
        push_half_disc(&mut out, [10.0, 10.0], 5.0, f32::NAN, [1.0; 4], 6, 0.0);
        push_half_disc(&mut out, [10.0, 10.0], 0.0, 0.0, [1.0; 4], 6, 0.0);
        push_rounded_rect_xform(&mut out, [f32::NAN, 0.0, 20.0, 10.0], 2.0, [1.0; 4], 0.0, &id);
        tessellate_hold_indicator(&mut out, f32::NAN);
        tessellate_hold_indicator(&mut out, 0.0);
        tessellate_laser(
            &mut out,
            &LaserPose {
                x: f32::NAN,
                y: 10.0,
                radius: 6.0,
                core_radius: 2.0,
                glow_radius: 10.0,
            },
        );
        assert!(out.is_empty(), "degenerate/non-finite inputs must emit zero vertices");

        // NaN extra_feather / duty_cycle / corner radius sanitize to safe finite vertices
        push_disc(&mut out, 50.0, 50.0, 8.0, [1.0; 4], f32::NAN);
        push_dashed_ring(&mut out, [50.0, 50.0], 12.0, 2.0, [1.0; 4], 8, f32::NAN);
        push_rounded_rect_xform(
            &mut out,
            [10.0, 10.0, 40.0, 20.0],
            f32::NAN,
            [1.0; 4],
            f32::NAN,
            &id,
        );
        assert_eq!(out.len(), 18);
        assert!(out.iter().all(|v| {
            v.pos[0].is_finite()
                && v.pos[1].is_finite()
                && v.aa.iter().all(|a| a.is_finite())
                && v.sdf.iter().all(|s| s.is_finite())
        }));
    }

    #[test]
    fn vb_capacity_respects_max_buffer_limit_without_overflow() {
        let mut low = 0u32;
        let mut peak = 0usize;

        // Capped by max_capacity even when len exceeds it (never overflows next_power_of_two)
        let cap = compute_vb_target_capacity_bounded(usize::MAX, 0, 100_000, &mut low, &mut peak);
        assert_eq!(cap, Some(100_000));

        // Zero max_capacity returns None cleanly
        assert_eq!(
            compute_vb_target_capacity_bounded(100, 0, 0, &mut low, &mut peak),
            None
        );

        // Already at max_capacity -> no redundant reallocation
        assert_eq!(
            compute_vb_target_capacity_bounded(120_000, 100_000, 100_000, &mut low, &mut peak),
            None
        );
    }

    #[test]
    fn reversal_180_degree_polyline_has_consistent_winding_and_no_bowtie() {
        let tri_area2 = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| -> f32 {
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        };

        for reversal_end in [Point::new(0.0, 0.0), Point::new(0.0, 0.01)] {
            let mut out = Vec::new();
            let mut scratch = TessScratch {
                smoothed: vec![Point::new(0.0, 0.0), Point::new(100.0, 0.0), reversal_end],
                ..Default::default()
            };
            let radius = 10.0;
            let outer_r = radius + 1.5;
            tessellate_polyline_scratch(
                &mut out,
                &mut scratch,
                (0.0, 0.0),
                radius,
                [1.0, 1.0, 0.0, 0.4],
                0.0,
            );

            // First 12 vertices are the 2 ribbon quads (4 triangles). Every triangle must have
            // strictly positive signed area (~200 * outer_r) with zero bowtie sign-flips.
            assert!(out.len() >= 12);
            for tri in out[..12].as_chunks::<3>().0 {
                let area2 = tri_area2(tri[0].pos, tri[1].pos, tri[2].pos);
                assert!(
                    area2 > 150.0 * outer_r,
                    "bowtie or collapsed ribbon triangle on 180° reversal: area2={area2}"
                );
            }
            assert!(out
                .iter()
                .all(|v| v.pos[0].is_finite() && v.pos[1].is_finite()));
        }
    }

    #[test]
    fn ink_cache_fingerprint_is_stable_on_held_board_and_invalidates_on_mutations() {
        let now = Instant::now();
        let mut ink = InkCanvas::new([0.4, 0.7, 1.0, 1.0]);
        ink.set_hold_mode(true);
        ink.begin(Point::new(10.0, 10.0), 6.0);
        for i in 1..=200 {
            ink.extend(Point::new(10.0 + i as f32 * 2.0, 10.0 + (i as f32).sin() * 20.0));
        }
        ink.end(0.0);

        let fp0 = ink_cache_fingerprint(&ink, now, None, [1440.0, 900.0], 2.0);
        // Advancing time on a held (non-fading) board keeps fingerprint identical.
        let fp1 = ink_cache_fingerprint(
            &ink,
            now + Duration::from_secs(30),
            None,
            [1440.0, 900.0],
            2.0,
        );
        assert_eq!(fp0, fp1);

        // Hover change invalidates.
        let fp_hover = ink_cache_fingerprint(&ink, now, Some(0), [1440.0, 900.0], 2.0);
        assert_ne!(fp0, fp_hover);

        // Viewport scale change invalidates.
        let fp_dpi = ink_cache_fingerprint(&ink, now, None, [1440.0, 900.0], 1.5);
        assert_ne!(fp0, fp_dpi);

        // New stroke (bumps InkCanvas::version) invalidates.
        ink.begin(Point::new(50.0, 50.0), 6.0);
        ink.extend(Point::new(80.0, 80.0));
        let fp_draw = ink_cache_fingerprint(&ink, now, None, [1440.0, 900.0], 2.0);
        assert_ne!(fp0, fp_draw);
    }

    #[test]
    fn transparent_surface_alpha_mode_selects_non_opaque_on_metal_and_vulkan() {
        use wgpu::CompositeAlphaMode as M;

        // macOS Metal only advertises [Opaque, PostMultiplied]: transparent overlays MUST
        // pick PostMultiplied so CAMetalLayer.setOpaque(NO) is set (never Opaque).
        assert_eq!(
            choose_surface_alpha_mode(&[M::Opaque, M::PostMultiplied], true),
            M::PostMultiplied
        );
        // Vulkan/Wayland: prefer PreMultiplied when available.
        assert_eq!(
            choose_surface_alpha_mode(&[M::Opaque, M::PreMultiplied, M::PostMultiplied, M::Inherit], true),
            M::PreMultiplied
        );
        // X11/Vulkan fallback when only Opaque + Inherit are exposed.
        assert_eq!(
            choose_surface_alpha_mode(&[M::Opaque, M::Inherit], true),
            M::Inherit
        );
        // DX12 DWM fallback when only Opaque is exposed.
        assert_eq!(choose_surface_alpha_mode(&[M::Opaque], true), M::Opaque);
        // Non-transparent windows (Settings) always keep the default opaque mode.
        assert_eq!(
            choose_surface_alpha_mode(&[M::Opaque, M::PostMultiplied], false),
            M::Opaque
        );
    }

    #[test]
    fn present_mode_and_suboptimal_reconfigure_prevent_wayland_swapchain_thrashing() {
        use wgpu::PresentMode as P;

        // Transparent surfaces prefer Mailbox (non-blocking on Wayland), falling back to Fifo.
        assert_eq!(
            choose_surface_present_mode(&[P::Fifo, P::Mailbox], true),
            P::Mailbox
        );
        assert_eq!(choose_surface_present_mode(&[P::Fifo], true), P::Fifo);
        assert_eq!(choose_surface_present_mode(&[], true), P::Fifo);
        assert_eq!(
            choose_surface_present_mode(&[P::Immediate], false),
            P::Immediate
        );

        // Suboptimal without size mismatch reconfigures once per size, then stops thrashing.
        let mut tracker = None;
        assert!(should_reconfigure_after_present(
            true,
            false,
            (1920, 1080),
            &mut tracker
        ));
        assert!(!should_reconfigure_after_present(
            true,
            false,
            (1920, 1080),
            &mut tracker
        ));
        // A different size or a size mismatch always reconfigures.
        assert!(should_reconfigure_after_present(
            true,
            false,
            (2560, 1440),
            &mut tracker
        ));
        assert!(should_reconfigure_after_present(
            false,
            true,
            (2560, 1440),
            &mut tracker
        ));
        // Optimal frame resets tracker so a future suboptimal transition reconfigures once again.
        assert!(!should_reconfigure_after_present(
            false,
            false,
            (2560, 1440),
            &mut tracker
        ));
        assert!(should_reconfigure_after_present(
            true,
            false,
            (2560, 1440),
            &mut tracker
        ));
    }

    #[test]
    fn surface_error_retry_delay_backs_off_cleanly() {
        assert_eq!(surface_error_retry_delay(1, true), Duration::ZERO);
        assert_eq!(
            surface_error_retry_delay(1, false),
            Duration::from_millis(16)
        );
        assert_eq!(
            surface_error_retry_delay(2, true),
            Duration::from_millis(16)
        );
        assert_eq!(
            surface_error_retry_delay(3, true),
            Duration::from_millis(50)
        );
        assert_eq!(
            surface_error_retry_delay(10, true),
            Duration::from_millis(100)
        );
    }
}
