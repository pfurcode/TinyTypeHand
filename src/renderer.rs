use crate::arm_physics::{HandPose, LaserPose};
use crate::ink::{InkCanvas, InkStroke, Point};
use crate::pointer_style::HandAsset;
use crate::typewriter::{
    StripPhase, TypeStrip, TypewriterOverlay, CELL_ADVANCE_PX, FONT_SIZE_PX, STRIP_PAD_X,
    STRIP_PAD_Y,
};
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Instant;
use wgpu::util::DeviceExt;
use winit::window::Window;

const OVERLAY_WGSL: &str = r#"
struct Uniforms {
    screen_size: vec2<f32>,
    spotlight_center: vec2<f32>,
    spotlight_params: vec4<f32>, // x: radius_px, y: feather_px, z: dim_opacity, w: enabled
    surface_params: vec4<f32>,   // x: is_srgb (0 or 1), y: scale_factor, z/w: reserved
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
        sd = length(p) - in.aa.z;
    } else if (mode == 2) {
        // Ring: aa.z = mid_radius, sdf.y = half_thickness
        sd = abs(length(p) - in.aa.z) - in.sdf.y;
    } else if (mode == 3) {
        // Rounded rect (or quad when corner_r == 0): aa.z = half_w, sdf.y = half_h, sdf.z = corner_r
        let b = vec2<f32>(in.aa.z, in.sdf.y);
        let r = in.sdf.z;
        let q = abs(p) - (b - vec2<f32>(r));
        sd = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
    } else if (mode == 4) {
        // Dashed ring with crisp radial + angular AA
        let r_len = length(p);
        let d_rad = abs(r_len - in.aa.z) - in.sdf.y;
        let period = 6.28318530718 / max(in.sdf.z, 1.0);
        // Avoid undefined atan2(0.0, 0.0) NaN propagation into screen-space derivatives.
        let safe_p = select(p, vec2<f32>(1.0, 0.0), r_len < 1e-4);
        let ang = atan2(safe_p.y, safe_p.x) + 3.14159265359;
        let cell = ((ang % period) + period) % period - period * 0.5;
        let half_dash = period * in.sdf.w * 0.5;
        let d_ang = (abs(cell) - half_dash) * max(r_len, 1.0);
        sd = max(d_rad, d_ang);
    }
    // Compute derivatives unconditionally in uniform control flow for naga validation.
    let px_w = max(length(vec2<f32>(dpdx(sd), dpdy(sd))), 1e-4);
    if (mode > 0) {
        let half_w = max(0.5 * px_w + max(in.aa.w, 0.0), 1e-4);
        let cov = 1.0 - smoothstep(-half_w, half_w, sd);
        a = a * cov;
    }
    // Convert sRGB vertex colors into linear space on *Srgb targets before premultiplying.
    let rgb = select(in.color.rgb, srgb_to_linear(in.color.rgb), u.surface_params.x > 0.5);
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

        let out_a = clamp(a * in.params.y, 0.0, 1.0);
        return vec4<f32>(0.0, 0.0, 0.0, out_a);
    }
    // Hand texture is uploaded premultiplied in linear space via Rgba8UnormSrgb.
    if (u.surface_params.x > 0.5 || main_c.a <= 1e-4) {
        return main_c;
    }
    let straight = clamp(main_c.rgb / main_c.a, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(linear_to_srgb(straight) * main_c.a, main_c.a);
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
    let rgb = select(in.color.rgb, srgb_to_linear(in.color.rgb), u.surface_params.x > 0.5);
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
    let d = length(in.screen_pos - u.spotlight_center);
    let radius = max(u.spotlight_params.x, 1.0);
    let feather = max(u.spotlight_params.y, 1.0);
    let mask = smoothstep(radius, radius + feather, d);
    // Interleaved gradient noise dither (±0.5 LSB) eliminates 8-bit concentric banding.
    let ign = fract(52.9829189 * fract(dot(in.clip_pos.xy, vec2<f32>(0.06711056, 0.00583715))));
    let dither = (ign - 0.5) / 255.0;
    let a = clamp(mask * u.spotlight_params.z + dither, 0.0, 1.0);
    return vec4<f32>(0.0, 0.0, 0.0, a);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    screen_size: [f32; 2],
    spotlight_center: [f32; 2],
    spotlight_params: [f32; 4],
    surface_params: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresentationVisuals {
    pub spotlight_enabled: bool,
    pub spotlight_radius: f32,
    pub spotlight_dim_opacity: f32,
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
            spotlight_radius: 170.0,
            spotlight_dim_opacity: 0.62,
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
        let font = load_typewriter_font();
        let ascent_logical = font.as_scaled(PxScale::from(FONT_SIZE_PX * sf)).ascent() / sf;
        let hint_ascent_logical =
            font.as_scaled(PxScale::from(HINT_FONT_SIZE_PX * sf)).ascent() / sf;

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

        let mut atlas = Self {
            font,
            texture,
            bind_group,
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
        if pw > ATLAS_SIZE || ph > ATLAS_SIZE {
            self.cache.insert((ch, size_key), empty_glyph);
            return empty_glyph;
        }

        if self.cursor_x + pw > ATLAS_SIZE {
            self.cursor_x = 0;
            self.cursor_y += self.row_h;
            self.row_h = 0;
        }
        if self.cursor_y + ph > ATLAS_SIZE {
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

        let inv = 1.0 / ATLAS_SIZE as f32;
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
        "/usr/share/fonts/TTF/JetBrainsMonoNerdFont-Bold.ttf",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/TTF/CaskaydiaMonoNerdFont-Bold.ttf",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/TTF/DejaVuSansMono-Bold.ttf",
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

struct DynamicVertexBuffer<T: Pod> {
    cpu: Vec<T>,
    gpu: Option<wgpu::Buffer>,
    capacity: usize,
    label: &'static str,
}

impl<T: Pod> DynamicVertexBuffer<T> {
    fn new(label: &'static str) -> Self {
        Self {
            cpu: Vec::new(),
            gpu: None,
            capacity: 0,
            label,
        }
    }

    fn clear(&mut self) {
        self.cpu.clear();
    }

    fn upload(&mut self, gpu: &GpuContext) -> Option<(&wgpu::Buffer, u32)> {
        let len = self.cpu.len();
        if len == 0 {
            return None;
        }
        if len > self.capacity {
            let new_cap = len.next_power_of_two().max(512);
            let byte_size = (new_cap * std::mem::size_of::<T>()) as wgpu::BufferAddress;
            self.gpu = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: byte_size,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.capacity = new_cap;
        }
        let buf = self.gpu.as_ref()?;
        gpu.queue
            .write_buffer(buf, 0, bytemuck::cast_slice(&self.cpu));
        Some((buf, len as u32))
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
}

struct CachedHandTexture {
    bind_group: wgpu::BindGroup,
    src_w: u32,
    src_h: u32,
    padded_w: u32,
    padded_h: u32,
}

#[inline]
fn srgb_u8_to_linear(v: u8) -> f32 {
    let x = v as f32 / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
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
) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("overlay-msaa-color"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: OVERLAY_MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

pub struct OverlayRenderer {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    msaa_view: wgpu::TextureView,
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
    color_vb: DynamicVertexBuffer<ColorVertex>,
    glyph_vb: DynamicVertexBuffer<GlyphVertex>,
    tex_vb: DynamicVertexBuffer<TexVertex>,
    scratch: TessScratch,
    presentation_visuals: PresentationVisuals,
}

impl OverlayRenderer {
    pub fn new(
        gpu: &GpuContext,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
        scale_factor: f32,
    ) -> Self {
        let config = gpu.surface_config(&surface, width, height, true, true);
        surface.configure(&gpu.device, &config);
        let msaa_view = create_msaa_view(&gpu.device, config.format, config.width, config.height);

        let msaa_state = wgpu::MultisampleState {
            count: OVERLAY_MSAA_SAMPLES,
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

        let hand_sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("hand-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            anisotropy_clamp: 16,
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
            color_vb: DynamicVertexBuffer::new("overlay-color-vb"),
            glyph_vb: DynamicVertexBuffer::new("overlay-glyph-vb"),
            tex_vb: DynamicVertexBuffer::new("overlay-tex-vb"),
            scratch: TessScratch::default(),
            presentation_visuals: PresentationVisuals::default(),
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
        if width == 0 || height == 0 {
            return;
        }
        if self.config.width == width && self.config.height == height {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&gpu.device, &self.config);
        self.msaa_view = create_msaa_view(&gpu.device, self.config.format, width, height);
    }

    pub fn ensure_hand_texture(
        &mut self,
        gpu: &GpuContext,
        style_id: &str,
        asset: &HandAsset,
    ) {
        if self.hand_bind_groups.contains_key(style_id) {
            self.active_hand_style = Some(style_id.to_string());
            return;
        }

        let (src_w, src_h) = asset.rgba.dimensions();
        let padded_w = src_w + HAND_TEX_PAD * 2;
        let padded_h = src_h + HAND_TEX_PAD * 2;
        let mip_level_count = (padded_w.max(padded_h) as f32).log2().floor() as u32 + 1;

        // Convert straight-alpha sRGB source into padded linear-premultiplied RGBA f32.
        let mut level_lin = vec![[0.0f32; 4]; (padded_w * padded_h) as usize];
        let src_raw = asset.rgba.as_raw();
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
        self.hand_bind_groups.insert(
            style_id.to_string(),
            CachedHandTexture {
                bind_group,
                src_w,
                src_h,
                padded_w,
                padded_h,
            },
        );
        self.active_hand_style = Some(style_id.to_string());
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        gpu: &GpuContext,
        logical_w: f32,
        logical_h: f32,
        scale_factor: f32,
        ink: &InkCanvas,
        typewriter: &TypewriterOverlay,
        hand: Option<(&HandPose, &HandAsset)>,
        laser: Option<&LaserPose>,
        pointer_hidden: bool,
    ) {
        self.glyph_atlas.set_scale_factor(gpu, scale_factor);

        let visuals = self.presentation_visuals;
        gpu.queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::bytes_of(&Uniforms {
                screen_size: [logical_w.max(1.0), logical_h.max(1.0)],
                spotlight_center: visuals.spotlight_center,
                spotlight_params: [
                    visuals.spotlight_radius.max(1.0),
                    40.0,
                    visuals.spotlight_dim_opacity.clamp(0.0, 0.95),
                    if visuals.spotlight_enabled { 1.0 } else { 0.0 },
                ],
            }),
        );

        let now = Instant::now();
        self.color_vb.clear();
        self.glyph_vb.clear();
        self.tex_vb.clear();

        tessellate_ink(
            &mut self.color_vb.cpu,
            &mut self.scratch,
            ink,
            now,
            visuals.hovered_stroke_index,
        );
        tessellate_typewriter(
            &mut self.color_vb.cpu,
            &mut self.glyph_vb.cpu,
            &mut self.glyph_atlas,
            gpu,
            typewriter,
            logical_w,
            logical_h,
            now,
        );
        if visuals.hold_indicator_active {
            tessellate_hold_indicator(&mut self.color_vb.cpu, logical_w);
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
                self.surface.configure(&gpu.device, &self.config);
                return;
            }
            Err(_) => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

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
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.msaa_view,
                    resolve_target: Some(&view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            if visuals.spotlight_enabled && visuals.spotlight_dim_opacity > 0.001 {
                pass.set_pipeline(&self.spotlight_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.draw(0..3, 0..1);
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
    }
}

fn build_hand_quads(
    out: &mut Vec<TexVertex>,
    pose: &HandPose,
    asset: &HandAsset,
    tex: &CachedHandTexture,
) {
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
    let v_hand_top = map_v(m.hand_top);
    let v_wrist = map_v(m.wrist);
    let v_rod_end = map_v(m.rod_end);

    let rod_corners = pose.quad_corners(0.0, pose.rod_len);
    let hand_corners = pose.quad_corners(pose.rod_len, pose.rod_len + pose.hand_len);

    // Shadow pass first (expanded in local space so Gaussian blur never clips at quad edges).
    if pose.shadow_opacity > 0.001 {
        let blur_px = pose.shadow_radius.min(28.0);
        let shadow_params = [1.0, pose.shadow_opacity, blur_px, 0.0];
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

        let (s_rod, srv_t, srv_b) =
            make_shadow_quad(0.0, pose.rod_len, pad_px, 0.0, v_wrist, v_rod_end);
        push_tex_quad(out, s_rod, su0, su1, srv_t, srv_b, shadow_params);

        let (s_hand, shv_t, shv_b) = make_shadow_quad(
            pose.rod_len,
            pose.rod_len + pose.hand_len,
            0.0,
            pad_px,
            v_hand_top,
            v_wrist,
        );
        push_tex_quad(out, s_hand, su0, su1, shv_t, shv_b, shadow_params);
    }

    // Main rod + hand pass.
    let normal_params = [0.0, 1.0, 0.0, 0.0];
    push_tex_quad(out, rod_corners, u0, u1, v_wrist, v_rod_end, normal_params);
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
        if stroke.color[3] < 0.9 {
            tessellate_single_stroke(out, scratch, stroke, now, hovered_stroke_index == Some(idx));
        }
    }
    // Pass 1: opaque pen / arrow strokes on top.
    for (idx, stroke) in ink.strokes.iter().enumerate() {
        if stroke.color[3] >= 0.9 {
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
    if alpha <= 0.005 || stroke.points.is_empty() {
        return;
    }
    stroke.smoothed_points_into(&mut scratch.smoothed);
    let r = stroke.width * 0.5;
    let is_highlighter = stroke.color[3] < 0.9;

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
    let r = radius.max(6.0);
    let [cx, cy] = pos;
    // Subtle translucent coral-red reach fill.
    push_disc(out, cx, cy, r, [1.0, 0.26, 0.24, 0.12], 0.8);
    // Soft dark outer contrast ring so the cursor reads cleanly on light slides.
    push_ring(out, cx, cy, r + 1.0, 1.5, [0.0, 0.0, 0.0, 0.36]);
    // Crisp analytic-SDF dashed coral-red ring showing exact erase reach.
    push_dashed_ring(out, cx, cy, r, 2.0, [1.0, 0.34, 0.30, 0.92], 16, 0.62);
    // Tiny center pinpoint dot.
    push_disc(out, cx, cy, 2.0, [1.0, 0.95, 0.95, 0.88], 0.2);
}

fn tessellate_hold_indicator(out: &mut Vec<ColorVertex>, logical_w: f32) {
    let w = 52.0_f32;
    let h = 3.5_f32;
    let x = (logical_w - w) * 0.5;
    let y = 7.0_f32;
    let id = |px: f32, py: f32| [px, py];
    // Subtle warm amber glow + pill at top-center indicating persistent Hold Ink mode.
    push_rounded_rect_xform(
        out,
        x - 4.0,
        y - 2.5,
        w + 8.0,
        h + 5.0,
        4.5,
        [0.98, 0.78, 0.28, 0.22],
        2.5,
        &id,
    );
    push_rounded_rect_xform(
        out,
        x,
        y,
        w,
        h,
        1.75,
        [0.98, 0.78, 0.28, 0.85],
        0.0,
        &id,
    );
}

fn push_dashed_ring(
    out: &mut Vec<ColorVertex>,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    color: [f32; 4],
    dashes: usize,
    duty_cycle: f32,
) {
    let half_t = thickness * 0.5;
    let ext = radius + half_t + 2.0;
    let sdf = [4.0, half_t, dashes.max(4) as f32, duty_cycle.clamp(0.1, 0.95)];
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
    if scratch.smoothed.is_empty() {
        return;
    }
    let min_step = if color[3] < 0.9 {
        (radius * 0.25).clamp(0.5, 4.0)
    } else {
        0.5
    };
    scratch.clean.clear();
    for &p in &scratch.smoothed {
        if let Some(&last) = scratch.clean.last() {
            if last.dist(p) < min_step {
                continue;
            }
        }
        scratch.clean.push(p);
    }
    if let (Some(&orig_last), Some(&clean_last)) = (scratch.smoothed.last(), scratch.clean.last()) {
        if orig_last.dist(clean_last) >= 0.5 {
            scratch.clean.push(orig_last);
        }
    }
    let n = scratch.clean.len();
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
    for i in 0..n {
        let p = scratch.clean[i];
        let (ox, oy, scale) = if i == 0 {
            let (dx, dy) = scratch.dirs[0];
            (-dy * outer_r, dx * outer_r, outer_r)
        } else if i == n - 1 {
            let (dx, dy) = scratch.dirs[n - 2];
            (-dy * outer_r, dx * outer_r, outer_r)
        } else {
            let (dx0, dy0) = scratch.dirs[i - 1];
            let (dx1, dy1) = scratch.dirs[i];
            let (n0x, n0y) = (-dy0, dx0);
            let (n1x, n1y) = (-dy1, dx1);
            let bx = n0x + n1x;
            let by = n0y + n1y;
            let blen = bx.hypot(by);
            if blen < 1e-3 {
                (n1x * outer_r, n1y * outer_r, outer_r)
            } else {
                let mx = bx / blen;
                let my = by / blen;
                let dot = (mx * n0x + my * n0y).max(0.55);
                let scale = (outer_r / dot).min(outer_r * 1.8);
                (mx * scale, my * scale, scale)
            }
        };
        scratch.left.push([p.x + ox_off + ox, p.y + oy_off + oy]);
        scratch.right.push([p.x + ox_off - ox, p.y + oy_off - oy]);
        scratch.scales.push(scale);
    }

    let sdf = [1.0, 0.0, 0.0, 0.0];
    for i in 0..(n - 1) {
        let s0 = scratch.scales[i];
        let s1 = scratch.scales[i + 1];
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
            pos: scratch.right[i + 1],
            color,
            aa: [s1, 0.0, radius, extra_feather],
            sdf,
        };
        let v3 = ColorVertex {
            pos: scratch.left[i + 1],
            color,
            aa: [-s1, 0.0, radius, extra_feather],
            sdf,
        };
        out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
    }

    // Semicircular end caps that abut the ribbon edge without overlapping it.
    let (s_dx, s_dy) = scratch.dirs[0];
    let start_angle = (-s_dy).atan2(-s_dx);
    push_half_disc(
        out,
        scratch.clean[0].x + ox_off,
        scratch.clean[0].y + oy_off,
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
        scratch.clean[n - 1].x + ox_off,
        scratch.clean[n - 1].y + oy_off,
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
    // Circumscribe the arc slightly so wide highlighter caps never chord-clip.
    let chord_fix = 1.0 / (std::f32::consts::PI / (2.0 * segments as f32)).cos();
    let outer_r = (radius + 1.5 + extra_feather) * chord_fix;
    let sdf = [1.0, 0.0, 0.0, 0.0];
    let center = ColorVertex {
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
        out.extend_from_slice(&[center, v0, v1]);
    }
}

fn tessellate_laser(out: &mut Vec<ColorVertex>, laser: &LaserPose) {
    // Continuous band-free radial glow aura (outer soft halo + inner intense glow).
    push_disc(
        out,
        laser.x,
        laser.y,
        laser.radius,
        [1.0, 0.16, 0.12, 0.28],
        laser.glow_radius,
    );
    push_disc(
        out,
        laser.x,
        laser.y,
        laser.radius,
        [1.0, 0.16, 0.12, 0.42],
        laser.glow_radius * 0.45,
    );
    // Crisp red laser body.
    push_disc(out, laser.x, laser.y, laser.radius, [1.0, 0.16, 0.12, 1.0], 0.25);
    // Bright hot core.
    push_disc(
        out,
        laser.x,
        laser.y,
        laser.core_radius,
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

    // 1. Silky-smooth feathered SDF drop shadows (zero stepped polygon edges).
    push_rounded_rect_xform(
        color_out,
        x - 2.0,
        y + 8.0,
        w + 4.0,
        h + 4.0,
        18.0,
        [0.0, 0.0, 0.0, 0.34 * strip_alpha],
        14.0,
        &xform,
    );
    push_rounded_rect_xform(
        color_out,
        x,
        y + 3.0,
        w,
        h,
        16.0,
        [0.0, 0.0, 0.0, 0.28 * strip_alpha],
        5.0,
        &xform,
    );

    // 2. Crisp phase-aware outer hairline border + dark-glass typewriter ribbon body.
    let born_age = now.duration_since(strip.created_at).as_secs_f32();
    let phase_age = now.duration_since(strip.phase_started_at).as_secs_f32();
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
        x - 1.6,
        y - 1.6,
        w + 3.2,
        h + 3.2,
        17.5,
        hairline_col,
        0.0,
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
        0.0,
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

    // 4. Left-edge mechanical accent bar (full when Typing/Pinned, slightly dimmed when Holding).
    let bar_alpha = match strip.phase {
        StripPhase::Holding if !strip.hovered => 0.58,
        _ => 0.95,
    };
    push_rounded_rect_xform(
        color_out,
        x + 10.0,
        y + 14.0,
        5.0,
        (h - 28.0).max(10.0),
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
                x + 16.0,
                y + h - 4.5,
                fuse_w,
                3.0,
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
            lock_cx - 5.2,
            lock_cy - 2.0,
            10.4,
            8.2,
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
    let baseline_y = y + STRIP_PAD_Y + atlas.ascent_logical + 2.0;
    let text_start_x = x + STRIP_PAD_X;
    let sf = atlas.scale_factor;
    let snap_px = |v: f32| (v * sf).round() / sf;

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

        let cached = atlas.get_or_rasterize(gpu, g.ch, FONT_SIZE_PX);
        if cached.empty {
            continue;
        }

        // Center each glyph cleanly inside its monospace cell, snapping stationary glyphs to physical pixels.
        let center_adjust = (CELL_ADVANCE_PX - cached.advance) * 0.5;
        let pen_x = text_start_x + idx as f32 * CELL_ADVANCE_PX + center_adjust + gx_off;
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
                0.5,
            );
        }
    }

    // 8. Chunky mechanical hammer caret + Armed ping + Typing-only micro-hint.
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

        push_rounded_rect_xform(
            color_out,
            cx_pos,
            cy_pos,
            4.5,
            ch_h,
            2.0,
            [accent[0], accent[1], accent[2], blink * strip_alpha],
            0.0,
            &xform,
        );

        // Ultra-subtle typing-only micro-hint pill underneath (rasterized natively at 12px for crisp stems).
        if !strip.glyphs.is_empty() {
            let hint = "ENTER hold  |  SHIFT+ENTER lock";
            let h_adv = CELL_ADVANCE_PX * (HINT_FONT_SIZE_PX / FONT_SIZE_PX);
            let pill_w = hint.len() as f32 * h_adv + 20.0;
            let pill_h = 20.0;
            let pill_x = x + 4.0;
            let pill_y = y + h + 6.0;
            push_rounded_rect_xform(
                color_out,
                pill_x,
                pill_y,
                pill_w,
                pill_h,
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
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: [f32; 4],
    xform: &impl Fn(f32, f32) -> [f32; 2],
) {
    push_rounded_rect_xform(out, x, y, w, h, 0.0, color, 0.0, xform);
}

fn push_rounded_rect_xform(
    out: &mut Vec<ColorVertex>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    color: [f32; 4],
    extra_feather: f32,
    xform: &impl Fn(f32, f32) -> [f32; 2],
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let hw = w * 0.5;
    let hh = h * 0.5;
    let r = radius.min(hw).min(hh).max(0.0);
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

    #[test]
    fn overlay_wgsl_compiles_without_validation_errors() {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let Some(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
        })) else {
            return;
        };
        let (device, _queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("shader-test-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .expect("request_device");

        device.push_error_scope(wgpu::ErrorFilter::Validation);
        let _module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("overlay-shader-test"),
            source: wgpu::ShaderSource::Wgsl(OVERLAY_WGSL.into()),
        });
        let err = pollster::block_on(device.pop_error_scope());
        assert!(err.is_none(), "WGSL validation error: {err:?}");
    }
}
