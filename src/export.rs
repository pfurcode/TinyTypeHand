use crate::ink::{InkCanvas, InkStroke, Point};
use crate::preferences::write_file_atomic;
use crate::renderer::cached_typewriter_font;
use crate::typewriter::{char_cell_width, StripPhase, TypeStrip, TypewriterOverlay};
use ab_glyph::{Font, PxScale, ScaleFont};
use image::{ImageFormat, Rgba, RgbaImage};
use std::io::Cursor;
use std::path::Path;
use std::time::Instant;

const MAX_EXPORT_DIMENSION: u32 = 8192;

/// Renders all visible ink strokes and typewriter strips onto a crisp transparent RGBA image
/// and saves it atomically to `path` as a PNG (even if `path` has no `.png` extension).
pub fn export_annotations_png(
    path: &Path,
    width: u32,
    height: u32,
    ink: &InkCanvas,
    typewriter: &TypewriterOverlay,
) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("export path is empty".to_string());
    }
    if path.is_dir() {
        return Err(format!("export path is a directory: {}", path.display()));
    }
    let w = width.clamp(1, MAX_EXPORT_DIMENSION);
    let h = height.clamp(1, MAX_EXPORT_DIMENSION);
    let img = render_annotations_rgba(w, h, ink, typewriter);
    let mut png_bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
        .map_err(|e| format!("failed to encode PNG: {e}"))?;
    write_file_atomic(path, &png_bytes, false)
        .map_err(|e| format!("failed to write PNG {}: {e}", path.display()))
}

/// Software anti-aliased RGBA renderer for ink strokes + typewriter strips (transparent background).
pub fn render_annotations_rgba(
    width: u32,
    height: u32,
    ink: &InkCanvas,
    typewriter: &TypewriterOverlay,
) -> RgbaImage {
    let width = width.clamp(1, MAX_EXPORT_DIMENSION);
    let height = height.clamp(1, MAX_EXPORT_DIMENSION);
    let mut img = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]));
    let now = Instant::now();
    let mut stroke_mask: Vec<u8> = Vec::new();

    // Pass 0: translucent highlighter strokes underneath
    for stroke in &ink.strokes {
        if stroke.highlighter || stroke.color[3] < 0.9 {
            draw_stroke(&mut img, stroke, now, &mut stroke_mask);
        }
    }
    // Pass 1: opaque ink strokes & arrows on top
    for stroke in &ink.strokes {
        if !(stroke.highlighter || stroke.color[3] < 0.9) {
            draw_stroke(&mut img, stroke, now, &mut stroke_mask);
        }
    }

    // Pass 2: mechanical typewriter strips
    let visible_strips: Vec<&TypeStrip> = typewriter
        .strips()
        .iter()
        .filter(|s| s.phase != StripPhase::Exiting && !s.glyphs.is_empty())
        .collect();
    if !visible_strips.is_empty() {
        let font = cached_typewriter_font();
        for strip in visible_strips {
            draw_strip(&mut img, strip, font, width as f32, height as f32);
        }
    }

    img
}

#[inline]
fn blend_pixel(img: &mut RgbaImage, x: i32, y: i32, color: [f32; 4], cov: f32) {
    if x < 0 || y < 0 || !cov.is_finite() || !color[3].is_finite() {
        return;
    }
    let (xu, yu) = (x as u32, y as u32);
    if xu >= img.width() || yu >= img.height() {
        return;
    }
    let src_a = (color[3] * cov).clamp(0.0, 1.0);
    if !src_a.is_finite() || src_a <= 1e-4 {
        return;
    }
    let dst = img.get_pixel(xu, yu).0;
    let dst_a = dst[3] as f32 / 255.0;
    let out_a = src_a + dst_a * (1.0 - src_a);
    if !out_a.is_finite() || out_a <= 1e-4 {
        return;
    }
    let blend_ch = |src_c: f32, dst_u8: u8| -> u8 {
        let src_c = if src_c.is_finite() {
            src_c.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let dst_c = dst_u8 as f32 / 255.0;
        let out_c = (src_c * src_a + dst_c * dst_a * (1.0 - src_a)) / out_a;
        (out_c.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    img.put_pixel(
        xu,
        yu,
        Rgba([
            blend_ch(color[0], dst[0]),
            blend_ch(color[1], dst[1]),
            blend_ch(color[2], dst[2]),
            (out_a.clamp(0.0, 1.0) * 255.0).round() as u8,
        ]),
    );
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if !x.is_finite() {
        return 1.0;
    }
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[allow(clippy::too_many_arguments)]
fn rasterize_capsule_into_mask(
    mask: &mut [u8],
    mask_x0: i32,
    mask_y0: i32,
    mask_w: usize,
    mask_h: usize,
    a: Point,
    b: Point,
    radius: f32,
) {
    if !a.is_finite() || !b.is_finite() || !radius.is_finite() || radius <= 0.0 {
        return;
    }
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let ab_len = abx.hypot(aby);
    if !ab_len.is_finite() {
        return;
    }
    let (ux, uy) = if ab_len <= 1e-5 {
        (0.0, 0.0)
    } else {
        (abx / ab_len, aby / ab_len)
    };

    let pad = radius + 1.5;
    let mask_x1 = mask_x0 + mask_w as i32 - 1;
    let mask_y1 = mask_y0 + mask_h as i32 - 1;
    let min_x = (a.x.min(b.x) - pad).floor().max(mask_x0 as f32) as i32;
    let max_x = (a.x.max(b.x) + pad).ceil().min(mask_x1 as f32) as i32;
    let min_y = (a.y.min(b.y) - pad).floor().max(mask_y0 as f32) as i32;
    let max_y = (a.y.max(b.y) + pad).ceil().min(mask_y1 as f32) as i32;
    if min_x > max_x || min_y > max_y {
        return;
    }

    for y in min_y..=max_y {
        let py = y as f32 + 0.5;
        let row_off = (y - mask_y0) as usize * mask_w;
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let t_len = if ab_len <= 1e-5 {
                0.0
            } else {
                ((px - a.x) * ux + (py - a.y) * uy).clamp(0.0, ab_len)
            };
            let cx = a.x + t_len * ux;
            let cy = a.y + t_len * uy;
            let dist = (px - cx).hypot(py - cy);
            let sd = dist - radius;
            let cov = 1.0 - smoothstep(-0.6, 0.6, sd);
            if cov > 0.002 {
                let cov_u8 = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
                let idx = row_off + (x - mask_x0) as usize;
                if cov_u8 > mask[idx] {
                    mask[idx] = cov_u8;
                }
            }
        }
    }
}

fn draw_stroke(img: &mut RgbaImage, stroke: &InkStroke, now: Instant, mask_buf: &mut Vec<u8>) {
    let alpha = stroke.opacity(now);
    if !alpha.is_finite()
        || alpha <= 0.005
        || stroke.points.is_empty()
        || !stroke.width.is_finite()
        || stroke.width <= 0.0
    {
        return;
    }
    let smoothed = stroke.smoothed_points();
    if smoothed.is_empty() {
        return;
    }
    let radius = (stroke.width * 0.5).clamp(0.5, 100.0);
    let color = [
        stroke.color[0],
        stroke.color[1],
        stroke.color[2],
        stroke.color[3] * alpha,
    ];
    if !color[3].is_finite() || color[3] <= 1e-4 {
        return;
    }
    let wings = stroke.arrowhead_segments();

    // Compute a tight screen-clipped AABB over all capsules & arrowhead wings so every stroke
    // (especially translucent highlighters and fading ink) composites with uniform opacity and
    // zero dark double-blending beads at overlapping segment joints.
    let mut min_xf = f32::INFINITY;
    let mut max_xf = f32::NEG_INFINITY;
    let mut min_yf = f32::INFINITY;
    let mut max_yf = f32::NEG_INFINITY;
    let mut include_pt = |p: Point| {
        if p.is_finite() {
            min_xf = min_xf.min(p.x);
            max_xf = max_xf.max(p.x);
            min_yf = min_yf.min(p.y);
            max_yf = max_yf.max(p.y);
        }
    };
    for &p in &smoothed {
        include_pt(p);
    }
    if let Some(w) = wings {
        for (a, b) in w {
            include_pt(a);
            include_pt(b);
        }
    }
    if !min_xf.is_finite() {
        return;
    }

    let pad = radius + 1.5;
    let x0 = (min_xf - pad).floor().max(0.0) as i32;
    let x1 = (max_xf + pad).ceil().min(img.width() as f32 - 1.0) as i32;
    let y0 = (min_yf - pad).floor().max(0.0) as i32;
    let y1 = (max_yf + pad).ceil().min(img.height() as f32 - 1.0) as i32;
    if x0 > x1 || y0 > y1 {
        return;
    }

    let mask_w = (x1 - x0 + 1) as usize;
    let mask_h = (y1 - y0 + 1) as usize;
    let total = match mask_w.checked_mul(mask_h) {
        Some(n) if n > 0 => n,
        _ => return,
    };
    mask_buf.clear();
    mask_buf.resize(total, 0u8);

    if smoothed.len() == 1 {
        rasterize_capsule_into_mask(mask_buf, x0, y0, mask_w, mask_h, smoothed[0], smoothed[0], radius);
    } else {
        for pair in smoothed.windows(2) {
            rasterize_capsule_into_mask(mask_buf, x0, y0, mask_w, mask_h, pair[0], pair[1], radius);
        }
    }
    if let Some(w) = wings {
        for (a, b) in w {
            rasterize_capsule_into_mask(mask_buf, x0, y0, mask_w, mask_h, a, b, radius);
        }
    }

    let is_highlighter = stroke.highlighter || stroke.color[3] < 0.9;
    if !is_highlighter {
        // Subtle soft drop shadow underneath opaque ink strokes (matching GPU overlay parity,
        // reusing the already-rasterized coverage mask at zero extra SDF cost).
        let shadow_col = [0.0, 0.0, 0.0, 0.18 * alpha];
        for my in 0..mask_h {
            let row = my * mask_w;
            let py = y0.saturating_add(my as i32).saturating_add(2);
            for mx in 0..mask_w {
                let cov_u8 = mask_buf[row + mx];
                if cov_u8 > 0 {
                    blend_pixel(
                        img,
                        x0.saturating_add(mx as i32).saturating_add(1),
                        py,
                        shadow_col,
                        cov_u8 as f32 / 255.0,
                    );
                }
            }
        }
    }

    for my in 0..mask_h {
        let row = my * mask_w;
        let py = y0 + my as i32;
        for mx in 0..mask_w {
            let cov_u8 = mask_buf[row + mx];
            if cov_u8 > 0 {
                blend_pixel(img, x0 + mx as i32, py, color, cov_u8 as f32 / 255.0);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rounded_rect(
    img: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    corner_r: f32,
    color: [f32; 4],
    extra_feather: f32,
) {
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return;
    }
    let feather = if extra_feather.is_finite() {
        extra_feather.max(0.0)
    } else {
        0.0
    };
    let pad = 1.5 + feather;
    let min_x = (x - pad).floor().max(0.0) as i32;
    let max_x = (x + w + pad).ceil().min(img.width() as f32 - 1.0) as i32;
    let min_y = (y - pad).floor().max(0.0) as i32;
    let max_y = (y + h + pad).ceil().min(img.height() as f32 - 1.0) as i32;
    if min_x > max_x || min_y > max_y {
        return;
    }
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let hw = w * 0.5;
    let hh = h * 0.5;
    let corner_r = if corner_r.is_finite() { corner_r } else { 0.0 };
    let r = corner_r.min(hw).min(hh).max(0.0);
    let aa_half = 0.6 + feather;

    for py_i in min_y..=max_y {
        let py = py_i as f32 + 0.5;
        for px_i in min_x..=max_x {
            let px = px_i as f32 + 0.5;
            let qx = (px - cx).abs() - (hw - r);
            let qy = (py - cy).abs() - (hh - r);
            let sd = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            let cov = 1.0 - smoothstep(-aa_half, aa_half, sd);
            if cov > 0.002 {
                blend_pixel(img, px_i, py_i, color, cov);
            }
        }
    }
}

fn draw_disc(img: &mut RgbaImage, cx: f32, cy: f32, radius: f32, color: [f32; 4]) {
    if !cx.is_finite() || !cy.is_finite() || !radius.is_finite() || radius <= 0.0 {
        return;
    }
    let pad = radius + 1.5;
    let min_x = (cx - pad).floor().max(0.0) as i32;
    let max_x = (cx + pad).ceil().min(img.width() as f32 - 1.0) as i32;
    let min_y = (cy - pad).floor().max(0.0) as i32;
    let max_y = (cy + pad).ceil().min(img.height() as f32 - 1.0) as i32;
    if min_x > max_x || min_y > max_y {
        return;
    }
    for py_i in min_y..=max_y {
        let py = py_i as f32 + 0.5;
        for px_i in min_x..=max_x {
            let px = px_i as f32 + 0.5;
            let sd = (px - cx).hypot(py - cy) - radius;
            let cov = 1.0 - smoothstep(-0.6, 0.6, sd);
            if cov > 0.002 {
                blend_pixel(img, px_i, py_i, color, cov);
            }
        }
    }
}

fn draw_ring(
    img: &mut RgbaImage,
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
    let pad = radius + half_t + 1.5;
    let min_x = (cx - pad).floor().max(0.0) as i32;
    let max_x = (cx + pad).ceil().min(img.width() as f32 - 1.0) as i32;
    let min_y = (cy - pad).floor().max(0.0) as i32;
    let max_y = (cy + pad).ceil().min(img.height() as f32 - 1.0) as i32;
    if min_x > max_x || min_y > max_y {
        return;
    }
    for py_i in min_y..=max_y {
        let py = py_i as f32 + 0.5;
        for px_i in min_x..=max_x {
            let px = px_i as f32 + 0.5;
            let sd = ((px - cx).hypot(py - cy) - radius).abs() - half_t;
            let cov = 1.0 - smoothstep(-0.6, 0.6, sd);
            if cov > 0.002 {
                blend_pixel(img, px_i, py_i, color, cov);
            }
        }
    }
}

fn draw_strip(
    img: &mut RgbaImage,
    strip: &TypeStrip,
    font: &ab_glyph::FontVec,
    screen_w: f32,
    screen_h: f32,
) {
    let (x, y, w, h) = strip.layout_rect(screen_w, screen_h);
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return;
    }
    let accent = if strip.phase == StripPhase::Pinned {
        [0.98, 0.78, 0.28, 1.0]
    } else {
        strip.accent_color
    };

    // 1. Soft feathered SDF drop shadows underneath the ribbon (GPU overlay parity).
    draw_rounded_rect(
        img,
        x - 2.0,
        y + 8.0,
        w + 4.0,
        h + 4.0,
        18.0,
        [0.0, 0.0, 0.0, 0.34],
        14.0,
    );
    draw_rounded_rect(
        img,
        x,
        y + 3.0,
        w,
        h,
        16.0,
        [0.0, 0.0, 0.0, 0.28],
        5.0,
    );

    // 2. Phase-aware outer hairline border + dark-glass body + subtle top sheen.
    let border_col = match strip.phase {
        StripPhase::Pinned => [0.98, 0.78, 0.28, 0.48],
        StripPhase::Holding => [1.0, 0.98, 0.94, 0.20],
        _ => [accent[0], accent[1], accent[2], 0.45],
    };
    draw_rounded_rect(
        img,
        x - 1.5,
        y - 1.5,
        w + 3.0,
        h + 3.0,
        17.5,
        border_col,
        0.0,
    );
    draw_rounded_rect(img, x, y, w, h, 16.0, [0.075, 0.075, 0.105, 0.94], 0.0);
    if w > 34.0 {
        draw_rounded_rect(
            img,
            x + 16.0,
            y + 1.2,
            w - 32.0,
            1.5,
            0.0,
            [1.0, 1.0, 1.0, 0.10],
            0.0,
        );
    }

    // 3. Left-edge mechanical accent bar.
    draw_rounded_rect(
        img,
        x + 10.0,
        y + 14.0,
        5.0,
        (h - 28.0).max(10.0),
        2.5,
        [accent[0], accent[1], accent[2], 0.95],
        0.0,
    );

    // 4. Geometric gold padlock badge at top-right when Pinned (matching GPU overlay).
    if strip.phase == StripPhase::Pinned {
        let lock_cx = x + w - 16.0;
        let lock_cy = y + 16.0;
        let gold = [0.98, 0.78, 0.28, 0.86];
        draw_ring(img, lock_cx, lock_cy - 3.0, 3.4, 1.5, gold);
        draw_rounded_rect(
            img,
            lock_cx - 5.2,
            lock_cy - 2.0,
            10.4,
            8.2,
            2.0,
            gold,
            0.0,
        );
        draw_disc(img, lock_cx, lock_cy + 2.0, 1.3, [0.08, 0.08, 0.11, 0.92]);
    }

    let font_px = strip.font_size_px();
    if !font_px.is_finite() || font_px <= 0.0 {
        return;
    }
    let cell_adv = strip.cell_advance_px();
    let pad_x = strip.pad_x();
    let pad_y = strip.pad_y();
    let font_scale = if strip.font_scale.is_finite() {
        strip.font_scale.clamp(0.5, 4.0)
    } else {
        1.0
    };
    let scaled = font.as_scaled(PxScale::from(font_px));
    let baseline_y = y + pad_y + scaled.ascent() + 2.0 * font_scale;
    let text_start_x = x + pad_x;

    let mut running_glyph_x = 0.0_f32;
    for g in &strip.glyphs {
        let cell_units = char_cell_width(g.ch);
        let glyph_x = running_glyph_x;
        running_glyph_x += cell_units * cell_adv;

        let gid = font.glyph_id(g.ch);
        let adv = scaled.h_advance(gid);
        let cell_w = if cell_units > 0.0 {
            cell_units * cell_adv
        } else {
            cell_adv
        };
        let cell_left = if cell_units > 0.0 {
            text_start_x + glyph_x
        } else {
            text_start_x + (glyph_x - cell_adv).max(0.0)
        };
        let pen_x = cell_left + (cell_w - adv) * 0.5;
        if !pen_x.is_finite() || !baseline_y.is_finite() {
            continue;
        }
        let glyph = gid.with_scale_and_position(
            PxScale::from(font_px),
            ab_glyph::point(pen_x, baseline_y),
        );
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bb = outlined.px_bounds();
            let base_x = bb.min.x.floor() as i32;
            let base_y = bb.min.y.floor() as i32;
            // Subtle crisp glyph drop shadow first, then warm paper-white ink on top.
            outlined.draw(|gx, gy, cov| {
                let sx = base_x.saturating_add(gx as i32).saturating_add(2);
                let sy = base_y.saturating_add(gy as i32).saturating_add(3);
                blend_pixel(img, sx, sy, [0.0, 0.0, 0.0, 0.50], cov);
            });
            outlined.draw(|gx, gy, cov| {
                let px = base_x.saturating_add(gx as i32);
                let py = base_y.saturating_add(gy as i32);
                blend_pixel(img, px, py, [0.97, 0.95, 0.90, 1.0], cov);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_strokes_and_strips_to_transparent_png() {
        let mut ink = InkCanvas::new([1.0, 0.2, 0.2, 1.0]);
        ink.set_hold_mode(true);
        ink.begin(Point::new(20.0, 20.0), 6.0);
        ink.extend(Point::new(120.0, 80.0));
        ink.set_arrow(true);
        ink.end(0.0);

        let mut tw = TypewriterOverlay::new();
        tw.set_hold_mode(true);
        let now = Instant::now();
        for ch in "OK".chars() {
            tw.type_char(ch, 50.0, 160.0, 400.0, [0.4, 0.7, 1.0, 1.0], now);
        }
        tw.commit_line(now);

        let img = render_annotations_rgba(400, 300, &ink, &tw);
        assert_eq!(img.dimensions(), (400, 300));
        // Corner stays completely transparent
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        // Stroke midpoint has visible red ink
        let mid = img.get_pixel(70, 50).0;
        assert!(mid[3] > 200 && mid[0] > 200);
    }

    #[test]
    fn translucent_highlighter_has_uniform_alpha_without_joint_beads() {
        let mut ink = InkCanvas::new([1.0, 1.0, 0.0, 0.4]);
        let mut pts = Vec::new();
        for i in 0..=20 {
            pts.push(Point::new(30.0 + i as f32 * 8.0, 80.0));
        }
        ink.strokes.push(InkStroke::from_parts(
            pts,
            [1.0, 1.0, 0.0, 0.4],
            24.0,
            false,
            true,
            None,
            None,
        ));
        let tw = TypewriterOverlay::new();
        let img = render_annotations_rgba(240, 160, &ink, &tw);

        // Alpha along the entire highlighter spine must stay right around 0.4 * 255 (~102),
        // NOT double-blended up to ~200+ at overlapping capsule joints.
        let expected = (0.4 * 255.0_f32).round() as i32;
        for x in 45..175 {
            let a = img.get_pixel(x, 80).0[3] as i32;
            assert!(
                (a - expected).abs() <= 2,
                "expected uniform highlighter alpha ~{expected} at x={x}, got {a}"
            );
        }
    }

    #[test]
    fn export_guards_zero_dims_non_finite_strokes_and_invalid_paths() {
        let mut ink = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        ink.strokes.push(InkStroke::from_parts(
            vec![
                Point::new(f32::NAN, 10.0),
                Point::new(f32::INFINITY, f32::NEG_INFINITY),
            ],
            [f32::NAN, 0.5, 0.5, 1.0],
            f32::NAN,
            false,
            false,
            None,
            None,
        ));
        let tw = TypewriterOverlay::new();

        // Zero dimensions clamp safely to 1x1 without panicking.
        let tiny = render_annotations_rgba(0, 0, &ink, &tw);
        assert_eq!(tiny.dimensions(), (1, 1));

        // Empty path and directory path fail cleanly without writing garbage.
        assert!(export_annotations_png(Path::new(""), 64, 64, &ink, &tw).is_err());
        let dir = std::env::temp_dir().join(format!(
            "tinytypehand_export_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        assert!(export_annotations_png(&dir, 64, 64, &ink, &tw).is_err());

        // Valid atomic PNG export produces a readable PNG even without .png extension.
        let out_file = dir.join("board_export_no_ext");
        export_annotations_png(&out_file, 64, 48, &ink, &tw).expect("PNG export should succeed");
        let reader = image::ImageReader::open(&out_file)
            .expect("open exported PNG")
            .with_guessed_format()
            .expect("sniff exported PNG");
        assert_eq!(reader.format(), Some(ImageFormat::Png));
        let decoded = reader.decode().expect("exported file should be valid PNG");
        assert_eq!(decoded.width(), 64);
        assert_eq!(decoded.height(), 48);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pinned_strip_export_renders_drop_shadow_and_gold_lock_badge() {
        let ink = InkCanvas::new([0.4, 0.7, 1.0, 1.0]);
        let mut tw = TypewriterOverlay::new();
        let now = Instant::now();
        for ch in "PINNED".chars() {
            tw.type_char(ch, 60.0, 100.0, 500.0, [0.4, 0.7, 1.0, 1.0], now);
        }
        tw.pin_current(now);
        let strip = &tw.strips()[0];
        let (sx, sy, sw, sh) = strip.layout_rect(500.0, 320.0);

        let img = render_annotations_rgba(500, 320, &ink, &tw);

        // Soft drop shadow appears below the ribbon bottom edge (`y + h + 5`).
        let shadow_px = img
            .get_pixel((sx + sw * 0.5) as u32, (sy + sh + 5.0) as u32)
            .0;
        assert!(
            shadow_px[3] > 10 && shadow_px[3] < 200 && shadow_px[0] < 30,
            "expected soft dark drop shadow below ribbon, got {shadow_px:?}"
        );

        // Gold padlock body appears at top-right `(x + w - 16, y + 16)` (just left of keyhole dot).
        let lock_px = img
            .get_pixel((sx + sw - 19.0) as u32, (sy + 18.0) as u32)
            .0;
        assert!(
            lock_px[0] > 180 && lock_px[1] > 140 && lock_px[2] < 100 && lock_px[3] > 200,
            "expected gold padlock badge pixel on pinned strip, got {lock_px:?}"
        );
    }
}
