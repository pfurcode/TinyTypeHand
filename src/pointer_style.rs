use crate::preferences::{hex_rgba, write_file_atomic, Preferences};
use image::{
    imageops::{self, FilterType},
    ImageFormat, ImageReader, Limits, RgbaImage,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

const MAX_LOADED_HAND_CACHE: usize = 4;
const MAX_THUMBNAIL_CACHE: usize = 64;
const MAX_FAILED_STYLES: usize = 128;
/// Reject decompression bombs and oversized files before allocating full RGBA buffers.
const MAX_DECODE_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DECODE_ALLOC_BYTES: u64 = 256 * 1024 * 1024;
const MAX_DECODE_DIMENSION: u32 = 16_384;
const MAX_DECODE_PIXELS: u64 = 64_000_000;
/// Cap imported custom hands to a sensible Retina-ready dimension on disk & GPU.
const MAX_CUSTOM_HAND_DIMENSION: u32 = 2048;
/// Default thumbnail pixel dimension used by Settings / Toolbar caches.
const DEFAULT_THUMB_SIZE: u32 = 96;
/// On-disk thumbnail cache header constants (`TTH1` + 40-byte header + raw RGBA payload).
const THUMB_CACHE_MAGIC: [u8; 4] = *b"TTH1";
const THUMB_CACHE_VERSION: u32 = 1;
const THUMB_CACHE_HEADER_BYTES: usize = 40;

pub const INK_PURPLE: [f32; 4] = [0.53, 0.33, 0.95, 1.0];
pub const INK_RED: [f32; 4] = [1.0, 0.16, 0.12, 1.0];

#[derive(Debug, Clone)]
pub struct BuiltInHand {
    pub id: &'static str,
    pub title: &'static str,
    pub ink: [f32; 4],
}

pub const BUILT_IN_HANDS: &[BuiltInHand] = &[
    BuiltInHand { id: "lavender", title: "Lavender toy", ink: INK_PURPLE },
    BuiltInHand { id: "glove", title: "Cursor glove", ink: INK_PURPLE },
    BuiltInHand { id: "coral", title: "Coral vinyl", ink: INK_RED },
    BuiltInHand { id: "plush", title: "Plush", ink: [0x2F as f32 / 255.0, 0x86 as f32 / 255.0, 0xF0 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "robot", title: "Robot", ink: [0x16 as f32 / 255.0, 0xA8 as f32 / 255.0, 0x7A as f32 / 255.0, 1.0] },
    BuiltInHand { id: "pink", title: "Bubblegum", ink: [0xEE as f32 / 255.0, 0x4F as f32 / 255.0, 0x98 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "blue", title: "Sky", ink: [0x2F as f32 / 255.0, 0x86 as f32 / 255.0, 0xF0 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "mint", title: "Mint", ink: [0x16 as f32 / 255.0, 0xA8 as f32 / 255.0, 0x7A as f32 / 255.0, 1.0] },
    BuiltInHand { id: "lemon", title: "Lemon", ink: [0xF2 as f32 / 255.0, 0xB7 as f32 / 255.0, 0x05 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "black", title: "Midnight", ink: [0x1D as f32 / 255.0, 0x1D as f32 / 255.0, 0x21 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "chrome", title: "Chrome", ink: [0x6B as f32 / 255.0, 0x73 as f32 / 255.0, 0x80 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "holo", title: "Holo", ink: INK_PURPLE },
    BuiltInHand { id: "fuzzy", title: "Fuzzy", ink: INK_PURPLE },
    BuiltInHand { id: "wood", title: "Wood", ink: [0x9A as f32 / 255.0, 0x5E as f32 / 255.0, 0x2C as f32 / 255.0, 1.0] },
    BuiltInHand { id: "marble", title: "Marble", ink: [0x6B as f32 / 255.0, 0x73 as f32 / 255.0, 0x80 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "terrazzo", title: "Terrazzo", ink: [0xF0 as f32 / 255.0, 0x56 as f32 / 255.0, 0x1D as f32 / 255.0, 1.0] },
    BuiltInHand { id: "glass", title: "Glass", ink: [0x15 as f32 / 255.0, 0x97 as f32 / 255.0, 0xE5 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "jelly", title: "Jelly", ink: [0xA3 as f32 / 255.0, 0x3F as f32 / 255.0, 0xE6 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "pastel", title: "Pastel", ink: [0xEE as f32 / 255.0, 0x4F as f32 / 255.0, 0x98 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "pixel", title: "Pixel", ink: [0x1D as f32 / 255.0, 0x1D as f32 / 255.0, 0x21 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "lowpoly", title: "Low poly", ink: INK_PURPLE },
    BuiltInHand { id: "knit", title: "Knit", ink: INK_PURPLE },
    BuiltInHand { id: "skeleton", title: "Skeleton", ink: [0x9A as f32 / 255.0, 0x5E as f32 / 255.0, 0x2C as f32 / 255.0, 1.0] },
    BuiltInHand { id: "astro", title: "Astronaut", ink: [0x2F as f32 / 255.0, 0x86 as f32 / 255.0, 0xF0 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "space", title: "Space", ink: INK_RED },
    BuiltInHand { id: "monster", title: "Monster", ink: [0x3E as f32 / 255.0, 0x9E as f32 / 255.0, 0x2E as f32 / 255.0, 1.0] },
    BuiltInHand { id: "water", title: "Water", ink: [0x15 as f32 / 255.0, 0x97 as f32 / 255.0, 0xE5 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "lava", title: "Lava", ink: [0xF0 as f32 / 255.0, 0x56 as f32 / 255.0, 0x1D as f32 / 255.0, 1.0] },
    BuiltInHand { id: "grass", title: "Grass", ink: [0x3E as f32 / 255.0, 0x9E as f32 / 255.0, 0x2E as f32 / 255.0, 1.0] },
    BuiltInHand { id: "cactus", title: "Cactus", ink: [0x3E as f32 / 255.0, 0x9E as f32 / 255.0, 0x2E as f32 / 255.0, 1.0] },
    BuiltInHand { id: "choco", title: "Chocolate", ink: [0x9A as f32 / 255.0, 0x5E as f32 / 255.0, 0x2C as f32 / 255.0, 1.0] },
    BuiltInHand { id: "cloud", title: "Cloud", ink: [0x2F as f32 / 255.0, 0x86 as f32 / 255.0, 0xF0 as f32 / 255.0, 1.0] },
    BuiltInHand { id: "mech", title: "Mech", ink: [0xF0 as f32 / 255.0, 0x56 as f32 / 255.0, 0x1D as f32 / 255.0, 1.0] },
    BuiltInHand { id: "neon", title: "Neon", ink: [0xE0 as f32 / 255.0, 0x30 as f32 / 255.0, 0x9A as f32 / 255.0, 1.0] },
    BuiltInHand { id: "leaf", title: "Leaf", ink: [0x3E as f32 / 255.0, 0x9E as f32 / 255.0, 0x2E as f32 / 255.0, 1.0] },
    BuiltInHand { id: "cookie", title: "Gingerbread", ink: [0x9A as f32 / 255.0, 0x5E as f32 / 255.0, 0x2C as f32 / 255.0, 1.0] },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomHandMeta {
    pub id: String,
    pub name: String,
    pub ink: u32,
}

#[derive(Debug, Clone)]
pub struct StyleDescriptor {
    pub id: String,
    pub title: String,
    pub kind: StyleKind,
    pub ink: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleKind {
    Hand,
    Custom,
    Laser,
}

impl StyleKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hand => "hand",
            Self::Custom => "custom",
            Self::Laser => "laser",
        }
    }
}

#[derive(Debug, Clone)]
pub struct HandMetrics {
    pub aspect: f32,
    pub hand_top: f32,
    pub tip: f32,
    pub wrist: f32,
    pub rod_end: f32,
    pub tip_x: f32,
    pub rod_x: f32,
    pub hand_min_x: f32,
    pub hand_max_x: f32,
}

#[derive(Debug, Clone)]
pub struct HandAsset {
    pub rgba: RgbaImage,
    pub metrics: HandMetrics,
}

impl HandAsset {
    /// Measures a hand-on-a-stick RGBA image using the exact alpha-channel heuristics
    /// from TinyHand (`PointerStyle.swift:HandAsset.measure`).
    pub fn measure(rgba: &RgbaImage) -> Option<HandMetrics> {
        let w = rgba.width() as usize;
        let h = rgba.height() as usize;
        if w == 0 || h == 0 {
            return None;
        }
        let raw = rgba.as_raw();

        let count_row = |y: usize| -> usize {
            let mut n = 0usize;
            let row = y * w * 4;
            for x in 0..w {
                if raw[row + x * 4 + 3] > 128 {
                    n += 1;
                }
            }
            n
        };

        let center_row = |y: usize| -> f32 {
            let row = y * w * 4;
            let mut lo: i32 = -1;
            let mut hi: i32 = -1;
            for x in 0..w {
                if raw[row + x * 4 + 3] > 128 {
                    if lo < 0 {
                        lo = x as i32;
                    }
                    hi = x as i32;
                }
            }
            if lo < 0 {
                0.5
            } else {
                ((lo + hi) as f32 + 1.0) * 0.5 / w as f32
            }
        };

        let counts: Vec<usize> = (0..h).map(count_row).collect();
        let top = counts.iter().position(|&c| c > 0)?;
        let search_end = h.min(top + ((0.45 * h as f64) as usize).max(1));
        let max_w = counts[top..search_end].iter().copied().max().unwrap_or(0);
        if max_w == 0 {
            return None;
        }
        let fist = (top..h).find(|&y| (counts[y] as f64) > 0.6 * max_w as f64)?;
        let wrist = (fist..h).find(|&y| (counts[y] as f64) < 0.35 * max_w as f64)?;
        if wrist + 1 >= h {
            return None;
        }

        let last_row = counts.iter().rposition(|&c| c > 0)?;
        if last_row <= wrist {
            return None;
        }

        let rod_sample_y = (h - 1).min(wrist + h / 50);
        let rod_w = if counts[rod_sample_y] > 0 {
            counts[rod_sample_y]
        } else {
            counts[wrist..=last_row]
                .iter()
                .copied()
                .find(|&c| c > 0)?
        };
        let from = (h - 1).min(wrist + h / 33);
        let handle = (from..h).find(|&y| (counts[y] as f64) > 1.8 * rod_w as f64);
        let rod_end = handle.unwrap_or(last_row).max(wrist + 1).min(h - 1);
        if rod_end <= wrist || counts[wrist..=rod_end].iter().all(|&c| c == 0) {
            return None;
        }

        let mut min_x = w;
        let mut max_x = 0usize;
        for y in top..wrist {
            let row = y * w * 4;
            for x in 0..w {
                if raw[row + x * 4 + 3] > 128 {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
        }
        if min_x > max_x {
            min_x = 0;
            max_x = w.saturating_sub(1);
        }

        let fh = h as f32;
        let fw = w as f32;
        let hand_min_x = min_x as f32 / fw;
        let hand_max_x = ((max_x + 1).min(w) as f32 / fw).max((hand_min_x + 1.0 / fw).min(1.0));
        let tip_sample = (h - 1).min(top + h / 200);
        let tip_x_row = if counts[tip_sample] > 0 {
            tip_sample
        } else {
            top
        };
        let rod_mid = (wrist + rod_end) / 2;
        let rod_x_row = if counts[rod_mid] > 0 {
            rod_mid
        } else {
            (wrist..=rod_end).find(|&y| counts[y] > 0).unwrap_or(rod_mid)
        };
        Some(HandMetrics {
            aspect: fw / fh,
            hand_top: (top as f32 - 0.004 * fh).max(0.0) / fh,
            tip: top as f32 / fh,
            wrist: wrist as f32 / fh,
            rod_end: rod_end as f32 / fh,
            tip_x: center_row(tip_x_row),
            rod_x: center_row(rod_x_row),
            hand_min_x,
            hand_max_x,
        })
    }

    pub fn thumbnail(&self, size: u32) -> RgbaImage {
        let size = size.clamp(1, MAX_CUSTOM_HAND_DIMENSION);
        let iw = self.rgba.width();
        let ih = self.rgba.height();
        if iw == 0 || ih == 0 {
            return RgbaImage::new(size, size);
        }
        let w = iw as f32;
        let h = ih as f32;
        let m = &self.metrics;
        let min_x_f = if m.hand_min_x.is_finite() {
            m.hand_min_x.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let max_x_f = if m.hand_max_x.is_finite() {
            m.hand_max_x.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let (min_x_f, max_x_f) = if min_x_f <= max_x_f {
            (min_x_f, max_x_f)
        } else {
            (max_x_f, min_x_f)
        };
        let top_f = if m.hand_top.is_finite() {
            m.hand_top.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let wrist_f = if m.wrist.is_finite() {
            m.wrist.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let (top_f, wrist_f) = if top_f <= wrist_f {
            (top_f, wrist_f)
        } else {
            (wrist_f, top_f)
        };

        let hand_w = ((max_x_f - min_x_f) * w).max(1.0);
        let hand_h = ((wrist_f - top_f) * h).max(1.0);
        let side = hand_w.max(hand_h) * 1.06;
        let cx = (min_x_f + max_x_f) * 0.5 * w;
        let cy = (top_f + wrist_f) * 0.5 * h;
        let x0 = ((cx - side * 0.5).max(0.0).floor() as u32).min(iw - 1);
        let y0 = ((cy - side * 0.5).max(0.0).floor() as u32).min(ih - 1);
        let x1 = ((cx + side * 0.5).min(w).ceil() as u32)
            .min(iw)
            .max(x0 + 1);
        let y1 = ((cy + side * 0.5).min(h).ceil() as u32)
            .min(ih)
            .max(y0 + 1);

        let crop_w = x1 - x0;
        let crop_h = y1 - y0;
        let cropped = imageops::crop_imm(&self.rgba, x0, y0, crop_w, crop_h).to_image();

        // Preserve aspect ratio when the crop touches an image boundary.
        if crop_w == crop_h {
            return imageops::resize(&cropped, size, size, FilterType::Lanczos3);
        }
        let scale = (size as f32 / crop_w.max(crop_h) as f32).min(size as f32);
        let dst_w = ((crop_w as f32 * scale).round() as u32).clamp(1, size);
        let dst_h = ((crop_h as f32 * scale).round() as u32).clamp(1, size);
        let resized = imageops::resize(&cropped, dst_w, dst_h, FilterType::Lanczos3);
        let mut canvas = RgbaImage::new(size, size);
        let ox = ((size - dst_w) / 2) as i64;
        let oy = ((size - dst_h) / 2) as i64;
        imageops::replace(&mut canvas, &resized, ox, oy);
        canvas
    }
}

pub struct AssetStore {
    custom_hands: Vec<CustomHandMeta>,
    loaded_cache: HashMap<String, HandAsset>,
    cache_order: VecDeque<String>,
    thumbnails: HashMap<String, RgbaImage>,
    thumb_order: VecDeque<String>,
    failed_styles: HashSet<String>,
}

impl Default for AssetStore {
    fn default() -> Self {
        Self::new()
    }
}

impl AssetStore {
    pub fn new() -> Self {
        let custom_hands = Self::load_custom_manifest();
        Self {
            custom_hands,
            loaded_cache: HashMap::new(),
            cache_order: VecDeque::new(),
            thumbnails: HashMap::new(),
            thumb_order: VecDeque::new(),
            failed_styles: HashSet::new(),
        }
    }

    pub fn custom_dir() -> PathBuf {
        Preferences::app_data_dir().join("custom_hands")
    }

    pub fn thumb_cache_dir() -> PathBuf {
        Preferences::app_data_dir().join("thumb_cache")
    }

    fn custom_manifest_path() -> PathBuf {
        Self::custom_dir().join("manifest.json")
    }

    fn load_custom_manifest() -> Vec<CustomHandMeta> {
        let entries: Vec<CustomHandMeta> = fs::read_to_string(Self::custom_manifest_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        sanitize_custom_manifest(entries)
    }

    fn save_custom_manifest(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.custom_hands) {
            let final_path = Self::custom_manifest_path();
            if let Err(e) = write_file_atomic(&final_path, json.as_bytes(), true) {
                log::warn!("Failed to save custom hand manifest: {e}");
            }
        }
    }

    fn record_failed_style(&mut self, style_id: &str) {
        if self.failed_styles.len() >= MAX_FAILED_STYLES && !self.failed_styles.contains(style_id) {
            self.failed_styles.clear();
        }
        self.failed_styles.insert(style_id.to_string());
    }

    /// Clears cached positive & negative lookup state (including on-disk thumbnail cache) for `style_id`.
    pub fn invalidate_cache(&mut self, style_id: &str) {
        let normalized = normalize_style_id(style_id);
        self.loaded_cache.remove(normalized);
        self.cache_order.retain(|id| id != normalized);
        self.thumbnails.remove(normalized);
        self.thumb_order.retain(|id| id != normalized);
        self.failed_styles.remove(normalized);
        if is_safe_style_id(normalized) {
            remove_disk_thumbnails_in(&Self::thumb_cache_dir(), normalized);
        }
    }

    fn touch_lru(&mut self, style_id: &str) {
        self.cache_order.retain(|id| id != style_id);
        self.cache_order.push_back(style_id.to_string());
    }

    fn insert_loaded_cache(&mut self, style_id: String, asset: HandAsset) {
        self.cache_order.retain(|id| id != &style_id);
        while self.loaded_cache.len() >= MAX_LOADED_HAND_CACHE {
            if let Some(evict) = self.cache_order.pop_front() {
                self.loaded_cache.remove(&evict);
            } else {
                break;
            }
        }
        self.cache_order.push_back(style_id.clone());
        self.loaded_cache.insert(style_id, asset);
    }

    fn touch_thumb_lru(&mut self, style_id: &str) {
        self.thumb_order.retain(|id| id != style_id);
        self.thumb_order.push_back(style_id.to_string());
    }

    fn insert_thumbnail_cache(&mut self, style_id: String, thumb: RgbaImage) {
        self.thumb_order.retain(|id| id != &style_id);
        while self.thumbnails.len() >= MAX_THUMBNAIL_CACHE {
            if let Some(evict) = self.thumb_order.pop_front() {
                self.thumbnails.remove(&evict);
            } else {
                break;
            }
        }
        self.thumb_order.push_back(style_id.clone());
        self.thumbnails.insert(style_id, thumb);
    }

    pub fn all_styles(&self) -> Vec<StyleDescriptor> {
        let mut out = Vec::with_capacity(BUILT_IN_HANDS.len() + self.custom_hands.len() + 1);
        for h in BUILT_IN_HANDS {
            out.push(StyleDescriptor {
                id: h.id.to_string(),
                title: h.title.to_string(),
                kind: StyleKind::Hand,
                ink: h.ink,
            });
        }
        for c in &self.custom_hands {
            out.push(StyleDescriptor {
                id: c.id.clone(),
                title: c.name.clone(),
                kind: StyleKind::Custom,
                ink: hex_rgba(c.ink),
            });
        }
        out.push(StyleDescriptor {
            id: "laser".to_string(),
            title: "Laser dot".to_string(),
            kind: StyleKind::Laser,
            ink: INK_RED,
        });
        out
    }

    pub fn resolve_style(&self, id: &str) -> Option<StyleDescriptor> {
        let normalized = normalize_style_id(id);
        if normalized == "laser" {
            return Some(StyleDescriptor {
                id: "laser".into(),
                title: "Laser dot".into(),
                kind: StyleKind::Laser,
                ink: INK_RED,
            });
        }
        if let Some(h) = BUILT_IN_HANDS.iter().find(|h| h.id == normalized) {
            return Some(StyleDescriptor {
                id: h.id.into(),
                title: h.title.into(),
                kind: StyleKind::Hand,
                ink: h.ink,
            });
        }
        self.custom_hands
            .iter()
            .find(|c| c.id == normalized)
            .map(|c| StyleDescriptor {
                id: c.id.clone(),
                title: c.name.clone(),
                kind: StyleKind::Custom,
                ink: hex_rgba(c.ink),
            })
    }

    pub fn find_asset_path(relative: &str) -> Option<PathBuf> {
        // Build relative path using OS-native separators (safe with Windows `\\?\` verbatim paths)
        // and reject path traversal segments.
        let mut rel_path = PathBuf::new();
        for part in relative.split(['/', '\\']).filter(|p| !p.is_empty()) {
            if part == "." || part == ".." {
                return None;
            }
            rel_path.push(part);
        }
        if rel_path.as_os_str().is_empty() {
            return None;
        }
        let mut candidates = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("assets").join(&rel_path));
                candidates.push(dir.join("..").join("Resources").join(&rel_path));
                candidates.push(dir.join(&rel_path));
            }
        }
        candidates.push(PathBuf::from("assets").join(&rel_path));
        candidates.push(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(&rel_path),
        );
        candidates.into_iter().find(|p| p.exists())
    }

    fn find_hand_image_path(&self, style_id: &str) -> Option<PathBuf> {
        if !is_safe_style_id(style_id) {
            return None;
        }
        let custom_path = Self::custom_dir().join(format!("{style_id}.png"));
        if custom_path.exists() {
            Some(custom_path)
        } else {
            Self::find_asset_path(&format!("hand_{style_id}.png"))
        }
    }

    fn load_hand_image(&self, style_id: &str) -> Option<RgbaImage> {
        let path = self.find_hand_image_path(style_id)?;
        decode_image_bounded(&path).ok()
    }

    pub fn get_hand(&mut self, style_id: &str) -> Option<&HandAsset> {
        let normalized = normalize_style_id(style_id);
        if normalized == "laser" || !is_safe_style_id(normalized) {
            return None;
        }
        if self.loaded_cache.contains_key(normalized) {
            self.touch_lru(normalized);
            return self.loaded_cache.get(normalized);
        }
        if self.failed_styles.contains(normalized) {
            return None;
        }
        let Some(rgba) = self.load_hand_image(normalized) else {
            self.record_failed_style(normalized);
            return None;
        };
        let Some(metrics) = HandAsset::measure(&rgba) else {
            self.record_failed_style(normalized);
            return None;
        };
        self.insert_loaded_cache(normalized.to_string(), HandAsset { rgba, metrics });
        self.loaded_cache.get(normalized)
    }

    pub fn get_thumbnail(&mut self, style_id: &str) -> Option<&RgbaImage> {
        let normalized = normalize_style_id(style_id);
        if normalized == "laser" || !is_safe_style_id(normalized) {
            return None;
        }
        if self.thumbnails.contains_key(normalized) {
            self.touch_thumb_lru(normalized);
            return self.thumbnails.get(normalized);
        }
        if self.failed_styles.contains(normalized) {
            return None;
        }
        let cache_dir = Self::thumb_cache_dir();
        let src_path = self.find_hand_image_path(normalized);
        let src_sig = src_path.as_deref().and_then(file_signature);

        let thumb = if let Some(asset) = self.loaded_cache.get(normalized) {
            let t = asset.thumbnail(DEFAULT_THUMB_SIZE);
            if let Some(sig) = src_sig {
                save_disk_thumbnail_in(&cache_dir, normalized, DEFAULT_THUMB_SIZE, sig, &t);
            }
            t
        } else if let (Some(sig), Some(cached)) = (
            src_sig,
            src_sig.and_then(|s| load_disk_thumbnail_from(&cache_dir, normalized, DEFAULT_THUMB_SIZE, s)),
        ) {
            let _ = sig;
            cached
        } else {
            let Some(path) = src_path else {
                self.record_failed_style(normalized);
                return None;
            };
            let Ok(rgba) = decode_image_bounded(&path) else {
                self.record_failed_style(normalized);
                return None;
            };
            let Some(metrics) = HandAsset::measure(&rgba) else {
                self.record_failed_style(normalized);
                return None;
            };
            let asset = HandAsset { rgba, metrics };
            let t = asset.thumbnail(DEFAULT_THUMB_SIZE);
            if let Some(sig) = src_sig {
                save_disk_thumbnail_in(&cache_dir, normalized, DEFAULT_THUMB_SIZE, sig, &t);
            }
            t
        };
        self.insert_thumbnail_cache(normalized.to_string(), thumb);
        self.thumbnails.get(normalized)
    }

    pub fn import_custom_hand(&mut self, src_path: &Path, name: String) -> Result<String, String> {
        let mut img = decode_image_bounded(src_path)?;
        // Downscale oversized imports so disk storage, CPU measurement, and GPU upload stay fast & safe.
        let (iw, ih) = img.dimensions();
        if iw > MAX_CUSTOM_HAND_DIMENSION || ih > MAX_CUSTOM_HAND_DIMENSION {
            let scale = MAX_CUSTOM_HAND_DIMENSION as f32 / iw.max(ih) as f32;
            let nw = ((iw as f32 * scale).round() as u32).max(1);
            let nh = ((ih as f32 * scale).round() as u32).max(1);
            img = imageops::resize(&img, nw, nh, FilterType::Lanczos3);
        }
        let metrics = HandAsset::measure(&img).ok_or_else(|| {
            "Image needs a transparent background with a hand on a thin stick.".to_string()
        })?;
        let ink = dominant_ink_hex(&img);
        let dir = Self::custom_dir();
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let base_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let mut id = format!("custom_{base_ms}");
        let mut suffix = 1u32;
        while self.custom_hands.iter().any(|c| c.id == id)
            || dir.join(format!("{id}.png")).exists()
        {
            id = format!("custom_{base_ms}_{suffix}");
            suffix += 1;
        }
        let dst = dir.join(format!("{id}.png"));
        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .map_err(|e| format!("Could not encode custom hand PNG: {e}"))?;
        write_file_atomic(&dst, &png_bytes, false)
            .map_err(|e| format!("Could not save custom hand PNG: {e}"))?;
        let raw_name = if name.trim().is_empty() {
            src_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Custom Hand")
        } else {
            name.as_str()
        };
        let clean_name = sanitize_custom_name(raw_name);
        self.custom_hands.push(CustomHandMeta {
            id: id.clone(),
            name: clean_name,
            ink,
        });
        self.save_custom_manifest();
        self.failed_styles.remove(&id);
        let asset = HandAsset { rgba: img, metrics };
        let thumb = asset.thumbnail(DEFAULT_THUMB_SIZE);
        if let Some(sig) = file_signature(&dst) {
            save_disk_thumbnail_in(&Self::thumb_cache_dir(), &id, DEFAULT_THUMB_SIZE, sig, &thumb);
        }
        self.insert_thumbnail_cache(id.clone(), thumb);
        self.insert_loaded_cache(id.clone(), asset);
        Ok(id)
    }

    pub fn remove_custom_hand(&mut self, id: &str) {
        let before = self.custom_hands.len();
        self.custom_hands.retain(|c| c.id != id);
        if self.custom_hands.len() == before {
            return;
        }
        self.loaded_cache.remove(id);
        self.cache_order.retain(|x| x != id);
        self.thumbnails.remove(id);
        self.thumb_order.retain(|x| x != id);
        self.failed_styles.remove(id);
        if is_safe_style_id(id) {
            let _ = fs::remove_file(Self::custom_dir().join(format!("{id}.png")));
            remove_disk_thumbnails_in(&Self::thumb_cache_dir(), id);
        }
        self.save_custom_manifest();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SourceFileSignature {
    len: u64,
    mtime_secs: u64,
    mtime_nanos: u32,
}

fn file_signature(path: &Path) -> Option<SourceFileSignature> {
    let meta = fs::metadata(path).ok()?;
    let (mtime_secs, mtime_nanos) = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| (d.as_secs(), d.subsec_nanos()))
        .unwrap_or((0, 0));
    Some(SourceFileSignature {
        len: meta.len(),
        mtime_secs,
        mtime_nanos,
    })
}

fn fnv1a_bytes(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn thumb_cache_path(dir: &Path, style_id: &str, size: u32) -> PathBuf {
    dir.join(format!("{style_id}_{size}.tth"))
}

fn load_disk_thumbnail_from(
    dir: &Path,
    style_id: &str,
    size: u32,
    expected_sig: SourceFileSignature,
) -> Option<RgbaImage> {
    if !is_safe_style_id(style_id) || size == 0 {
        return None;
    }
    let path = thumb_cache_path(dir, style_id, size);
    let data = fs::read(&path).ok()?;
    let expected_payload = (size as usize).checked_mul(size as usize)?.checked_mul(4)?;
    if data.len() != THUMB_CACHE_HEADER_BYTES + expected_payload {
        return None;
    }
    if data[0..4] != THUMB_CACHE_MAGIC {
        return None;
    }
    let version = u32::from_le_bytes(data[4..8].try_into().ok()?);
    if version != THUMB_CACHE_VERSION {
        return None;
    }
    let src_len = u64::from_le_bytes(data[8..16].try_into().ok()?);
    let mtime_secs = u64::from_le_bytes(data[16..24].try_into().ok()?);
    let mtime_nanos = u32::from_le_bytes(data[24..28].try_into().ok()?);
    let width = u32::from_le_bytes(data[28..32].try_into().ok()?);
    let height = u32::from_le_bytes(data[32..36].try_into().ok()?);
    let stored_hash = u32::from_le_bytes(data[36..40].try_into().ok()?);
    if src_len != expected_sig.len
        || mtime_secs != expected_sig.mtime_secs
        || mtime_nanos != expected_sig.mtime_nanos
        || width != size
        || height != size
    {
        return None;
    }
    let payload = &data[THUMB_CACHE_HEADER_BYTES..];
    let hash64 = fnv1a_bytes(payload);
    let computed_hash = (hash64 ^ (hash64 >> 32)) as u32;
    if stored_hash != computed_hash {
        return None;
    }
    RgbaImage::from_raw(width, height, payload.to_vec())
}

fn save_disk_thumbnail_in(
    dir: &Path,
    style_id: &str,
    size: u32,
    sig: SourceFileSignature,
    thumb: &RgbaImage,
) {
    if !is_safe_style_id(style_id) || thumb.width() != size || thumb.height() != size {
        return;
    }
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let payload = thumb.as_raw();
    let hash64 = fnv1a_bytes(payload);
    let hash32 = (hash64 ^ (hash64 >> 32)) as u32;

    let mut buf = Vec::with_capacity(THUMB_CACHE_HEADER_BYTES + payload.len());
    buf.extend_from_slice(&THUMB_CACHE_MAGIC);
    buf.extend_from_slice(&THUMB_CACHE_VERSION.to_le_bytes());
    buf.extend_from_slice(&sig.len.to_le_bytes());
    buf.extend_from_slice(&sig.mtime_secs.to_le_bytes());
    buf.extend_from_slice(&sig.mtime_nanos.to_le_bytes());
    buf.extend_from_slice(&size.to_le_bytes());
    buf.extend_from_slice(&size.to_le_bytes());
    buf.extend_from_slice(&hash32.to_le_bytes());
    buf.extend_from_slice(payload);

    let final_path = thumb_cache_path(dir, style_id, size);
    let _ = write_file_atomic(&final_path, &buf, false);
}

fn remove_disk_thumbnails_in(dir: &Path, style_id: &str) {
    if !is_safe_style_id(style_id) {
        return;
    }
    let prefix = format!("{style_id}_");
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let matches = name.to_str().is_some_and(|s| {
            s.strip_prefix(&prefix)
                .and_then(|rest| rest.strip_suffix(".tth"))
                .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        });
        if matches {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn sanitize_custom_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "Custom Hand".to_string()
    } else {
        cleaned
    }
}

fn is_reserved_style_id(id: &str) -> bool {
    matches!(id, "laser" | "dot" | "sunny") || BUILT_IN_HANDS.iter().any(|h| h.id == id)
}

fn sanitize_custom_manifest(entries: Vec<CustomHandMeta>) -> Vec<CustomHandMeta> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        if !is_safe_style_id(&entry.id) || is_reserved_style_id(&entry.id) {
            continue;
        }
        if !seen.insert(entry.id.clone()) {
            continue;
        }
        out.push(CustomHandMeta {
            id: entry.id,
            name: sanitize_custom_name(&entry.name),
            ink: entry.ink & 0x00FF_FFFF,
        });
    }
    out
}

fn normalize_style_id(id: &str) -> &str {
    match id {
        "dot" => "laser",
        "sunny" => "coral",
        other => other,
    }
}

fn is_safe_style_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Decodes a PNG/WebP/JPEG using header sniffing with single-read TOCTOU protection,
/// file-size cap, decoder allocation limits, and strict dimension & pixel-count guards.
fn decode_image_bounded(path: &Path) -> Result<RgbaImage, String> {
    let file = File::open(path).map_err(|_| "Could not read that image file.".to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_DECODE_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read that image file.".to_string())?;
    if bytes.is_empty() {
        return Err("Image file is empty.".to_string());
    }
    if bytes.len() as u64 > MAX_DECODE_FILE_BYTES {
        return Err("Image file exceeds the maximum supported size (64 MB).".to_string());
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECODE_DIMENSION);
    limits.max_image_height = Some(MAX_DECODE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);

    let mut dim_reader = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|_| "Could not detect the image format.".to_string())?;
    dim_reader.limits(limits.clone());
    let (w, h) = dim_reader
        .into_dimensions()
        .map_err(|_| "Could not read image dimensions.".to_string())?;
    if w == 0 || h == 0 {
        return Err("Image has empty dimensions.".to_string());
    }
    if w > MAX_DECODE_DIMENSION || h > MAX_DECODE_DIMENSION {
        return Err(format!(
            "Image dimensions ({w}x{h}) exceed the maximum supported size ({MAX_DECODE_DIMENSION}px)."
        ));
    }
    if (w as u64).saturating_mul(h as u64) > MAX_DECODE_PIXELS {
        return Err("Image pixel count exceeds the maximum supported limit.".to_string());
    }

    let mut decode_reader = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|_| "Could not detect the image format.".to_string())?;
    decode_reader.limits(limits);
    let img = decode_reader
        .decode()
        .map_err(|_| "Could not decode that image file.".to_string())?;
    let rgba = img.to_rgba8();
    let (dw, dh) = rgba.dimensions();
    if dw == 0
        || dh == 0
        || dw > MAX_DECODE_DIMENSION
        || dh > MAX_DECODE_DIMENSION
        || (dw as u64).saturating_mul(dh as u64) > MAX_DECODE_PIXELS
    {
        return Err("Decoded image dimensions exceed supported bounds.".to_string());
    }
    Ok(rgba)
}

fn dominant_ink_hex(rgba: &RgbaImage) -> u32 {
    let (mut r_sum, mut g_sum, mut b_sum, mut count) = (0u64, 0u64, 0u64, 0u64);
    for (_, _, p) in rgba.enumerate_pixels() {
        if p[3] > 200 {
            let max_c = p[0].max(p[1]).max(p[2]);
            let min_c = p[0].min(p[1]).min(p[2]);
            if max_c.saturating_sub(min_c) > 25 {
                r_sum += p[0] as u64;
                g_sum += p[1] as u64;
                b_sum += p[2] as u64;
                count += 1;
            }
        }
    }
    if count == 0 {
        return 0x8754F2;
    }
    let r = (r_sum / count).min(255) as u32;
    let g = (g_sum / count).min(255) as u32;
    let b = (b_sum / count).min(255) as u32;
    (r << 16) | (g << 8) | b
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// Builds a synthetic hand-on-a-stick RGBA image:
    /// - transparent margin on top/bottom/sides
    /// - wide palm/fist in upper half (`hand_y0..hand_y1`, width `hand_w`)
    /// - thin stick below (`hand_y1..rod_y1`, width `rod_w`)
    /// - optional wider handle at bottom (`rod_y1..handle_y1`, width `handle_w`)
    #[allow(clippy::too_many_arguments)]
    fn make_synthetic_hand(
        w: u32,
        h: u32,
        hand_y0: u32,
        hand_y1: u32,
        hand_cx: u32,
        hand_half_w: u32,
        rod_y1: u32,
        rod_cx: u32,
        rod_half_w: u32,
        handle: Option<(u32, u32)>,
    ) -> RgbaImage {
        let mut img = RgbaImage::new(w, h);
        let fill_span = |img: &mut RgbaImage, y0: u32, y1: u32, cx: u32, half_w: u32| {
            let x0 = cx.saturating_sub(half_w);
            let x1 = (cx + half_w).min(w.saturating_sub(1));
            for y in y0..y1.min(h) {
                for x in x0..=x1 {
                    img.put_pixel(x, y, Rgba([135, 84, 242, 255]));
                }
            }
        };
        fill_span(&mut img, hand_y0, hand_y1, hand_cx, hand_half_w);
        fill_span(&mut img, hand_y1, rod_y1, rod_cx, rod_half_w);
        if let Some((handle_y1, handle_half_w)) = handle {
            fill_span(&mut img, rod_y1, handle_y1, rod_cx, handle_half_w);
        }
        img
    }

    #[test]
    fn measure_built_in_lavender_hand() {
        let mut store = AssetStore::new();
        let asset = store.get_hand("lavender").expect("lavender hand should load");
        let m = &asset.metrics;
        assert!(m.aspect > 0.1 && m.aspect < 2.0);
        assert!(m.tip < m.wrist);
        assert!(m.wrist < m.rod_end);
        assert!(m.tip_x > 0.0 && m.tip_x < 1.0);
        assert!(m.rod_x > 0.0 && m.rod_x < 1.0);
    }

    #[test]
    fn all_36_built_in_hands_measure_cleanly() {
        let mut store = AssetStore::new();
        for hand in BUILT_IN_HANDS {
            let asset = store
                .get_hand(hand.id)
                .unwrap_or_else(|| panic!("built-in hand '{}' failed to load/measure", hand.id));
            let m = &asset.metrics;
            assert!(
                m.aspect > 0.05 && m.aspect < 3.0,
                "{}: bad aspect {}",
                hand.id,
                m.aspect
            );
            assert!(
                m.hand_top <= m.tip && m.tip < m.wrist && m.wrist < m.rod_end && m.rod_end <= 1.0,
                "{}: bad vertical ordering top={} tip={} wrist={} rod_end={}",
                hand.id,
                m.hand_top,
                m.tip,
                m.wrist,
                m.rod_end
            );
            assert!(
                m.tip_x > 0.0 && m.tip_x < 1.0 && m.rod_x > 0.0 && m.rod_x < 1.0,
                "{}: bad x centers tip_x={} rod_x={}",
                hand.id,
                m.tip_x,
                m.rod_x
            );
            assert!(
                m.hand_min_x >= 0.0 && m.hand_min_x < m.hand_max_x && m.hand_max_x <= 1.0,
                "{}: bad hand x bounds {}..{}",
                hand.id,
                m.hand_min_x,
                m.hand_max_x
            );
        }
    }

    #[test]
    fn built_in_count_is_36() {
        assert_eq!(BUILT_IN_HANDS.len(), 36);
    }

    #[test]
    fn measure_rejects_empty_tiny_solid_transparent_and_stickless_images() {
        // 0x0 image
        assert!(HandAsset::measure(&RgbaImage::new(0, 0)).is_none());
        // 1x1 transparent & solid
        assert!(HandAsset::measure(&RgbaImage::new(1, 1)).is_none());
        let solid_1x1 = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 255]));
        assert!(HandAsset::measure(&solid_1x1).is_none());
        // Full transparent 100x200
        assert!(HandAsset::measure(&RgbaImage::new(100, 200)).is_none());
        // Full solid opaque 100x200 (no narrow wrist)
        let solid = RgbaImage::from_pixel(100, 200, Rgba([200, 100, 50, 255]));
        assert!(HandAsset::measure(&solid).is_none());
        // Floating blob with NO stick below it
        let mut floating = RgbaImage::new(100, 200);
        for y in 20..80 {
            for x in 20..80 {
                floating.put_pixel(x, y, Rgba([100, 180, 255, 255]));
            }
        }
        assert!(
            HandAsset::measure(&floating).is_none(),
            "stick-less floating hand should be rejected"
        );
    }

    #[test]
    fn measure_synthetic_hand_with_and_without_handle() {
        // Hand without handle: hand 20..80 (w=61), thin rod 80..190 (w=7)
        let img = make_synthetic_hand(100, 200, 20, 80, 50, 30, 190, 50, 3, None);
        let m = HandAsset::measure(&img).expect("synthetic hand without handle should measure");
        assert!((m.aspect - 0.5).abs() < 1e-4);
        assert!((m.tip - 0.10).abs() < 0.01);
        assert!((m.wrist - 0.40).abs() < 0.01);
        assert!((m.rod_end - 189.0 / 200.0).abs() < 0.01);
        assert!((m.tip_x - 0.505).abs() < 0.02);
        assert!((m.rod_x - 0.505).abs() < 0.02);
        assert!(m.hand_min_x >= 0.19 && m.hand_min_x <= 0.21);
        assert!(m.hand_max_x >= 0.80 && m.hand_max_x <= 0.82);

        // Hand with handle starting at y=150 (width=31 > 1.8 * 7)
        let img_handle =
            make_synthetic_hand(100, 200, 20, 80, 45, 30, 150, 52, 3, Some((195, 15)));
        let mh = HandAsset::measure(&img_handle).expect("synthetic hand with handle should measure");
        assert!((mh.wrist - 0.40).abs() < 0.01);
        assert!(
            (mh.rod_end - 0.75).abs() < 0.02,
            "rod_end should stop at handle start (~0.75), got {}",
            mh.rod_end
        );
        assert!((mh.tip_x - 0.455).abs() < 0.02);
        assert!((mh.rod_x - 0.525).abs() < 0.02);
    }

    #[test]
    fn thumbnail_handles_edge_hugging_hand_and_zero_size() {
        // Hand flush against left & top edge of the PNG
        let img = make_synthetic_hand(100, 200, 0, 70, 25, 25, 190, 25, 3, None);
        let metrics = HandAsset::measure(&img).expect("edge hand should measure");
        let asset = HandAsset { rgba: img, metrics };

        let thumb = asset.thumbnail(64);
        assert_eq!(thumb.dimensions(), (64, 64));
        // Should contain opaque hand pixels near center of the thumbnail
        let opaque_count = thumb.pixels().filter(|p| p[3] > 128).count();
        assert!(opaque_count > 100);

        // size=0 must not panic
        let tiny = asset.thumbnail(0);
        assert_eq!(tiny.dimensions(), (1, 1));
    }

    #[test]
    fn safe_style_id_and_alias_normalization() {
        assert!(is_safe_style_id("lavender"));
        assert!(is_safe_style_id("custom_12345_1"));
        assert!(is_safe_style_id("my-hand-2"));
        assert!(!is_safe_style_id(""));
        assert!(!is_safe_style_id("../secret"));
        assert!(!is_safe_style_id("foo/bar"));
        assert!(!is_safe_style_id("foo\\bar"));
        assert!(!is_safe_style_id("a.b"));

        let mut store = AssetStore::new();
        assert!(store.get_hand("dot").is_none());
        assert!(store.get_hand("../etc/passwd").is_none());
        // Legacy alias "sunny" resolves to "coral"
        assert!(store.get_hand("sunny").is_some());
    }

    #[test]
    fn negative_cache_and_lru_eviction() {
        let mut store = AssetStore::new();
        assert!(store.get_hand("nonexistent_hand_xyz").is_none());
        assert!(store.failed_styles.contains("nonexistent_hand_xyz"));
        store.invalidate_cache("nonexistent_hand_xyz");
        assert!(!store.failed_styles.contains("nonexistent_hand_xyz"));

        // Load 5 hands -> cache capacity is 4, oldest ("lavender") gets evicted unless touched
        assert!(store.get_hand("lavender").is_some());
        assert!(store.get_hand("glove").is_some());
        assert!(store.get_hand("coral").is_some());
        assert!(store.get_hand("plush").is_some());
        // Touch "lavender" so "glove" becomes LRU
        assert!(store.get_hand("lavender").is_some());
        assert!(store.get_hand("robot").is_some());
        assert_eq!(store.loaded_cache.len(), MAX_LOADED_HAND_CACHE);
        assert!(store.loaded_cache.contains_key("lavender"));
        assert!(!store.loaded_cache.contains_key("glove"));
    }

    #[test]
    fn decode_image_bounded_rejects_corrupt_and_empty_files() {
        let dir = std::env::temp_dir().join("tinytypehand_test_decode");
        let _ = fs::create_dir_all(&dir);

        let empty = dir.join("empty.png");
        fs::write(&empty, b"").unwrap();
        assert!(decode_image_bounded(&empty).is_err());

        let corrupt = dir.join("corrupt.png");
        fs::write(&corrupt, b"not a valid image at all").unwrap();
        assert!(decode_image_bounded(&corrupt).is_err());

        // Valid PNG with wrong extension (.jpg) should still decode via header sniffing
        let misnamed = dir.join("actually_png.jpg");
        let img = make_synthetic_hand(64, 128, 10, 50, 32, 20, 120, 32, 2, None);
        img.save_with_format(&misnamed, image::ImageFormat::Png)
            .unwrap();
        let decoded = decode_image_bounded(&misnamed).expect("sniffed PNG should decode");
        assert_eq!(decoded.dimensions(), (64, 128));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn disk_thumb_cache_hit_stale_corrupt_and_invalidation() {
        let dir = std::env::temp_dir().join(format!(
            "tinytypehand_test_thumb_cache_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);

        let sig = SourceFileSignature {
            len: 123_456,
            mtime_secs: 1_700_000_000,
            mtime_nanos: 42,
        };
        let mut thumb = RgbaImage::new(32, 32);
        thumb.put_pixel(10, 12, Rgba([135, 84, 242, 255]));
        thumb.put_pixel(20, 22, Rgba([255, 64, 32, 200]));

        // Cache miss before saving
        assert!(load_disk_thumbnail_from(&dir, "test_hand", 32, sig).is_none());

        // Save and verify exact pixel round-trip hit
        save_disk_thumbnail_in(&dir, "test_hand", 32, sig, &thumb);
        let loaded = load_disk_thumbnail_from(&dir, "test_hand", 32, sig)
            .expect("saved thumbnail should hit cache");
        assert_eq!(loaded.dimensions(), (32, 32));
        assert_eq!(loaded.as_raw(), thumb.as_raw());

        // Source mtime or file length change invalidates cache
        let stale_sig = SourceFileSignature {
            mtime_secs: sig.mtime_secs + 1,
            ..sig
        };
        assert!(load_disk_thumbnail_from(&dir, "test_hand", 32, stale_sig).is_none());
        let resized_sig = SourceFileSignature {
            len: sig.len + 10,
            ..sig
        };
        assert!(load_disk_thumbnail_from(&dir, "test_hand", 32, resized_sig).is_none());

        // Single bit-flip in payload is caught by checksum -> seamless fallback (None)
        let cache_file = thumb_cache_path(&dir, "test_hand", 32);
        let mut bytes = fs::read(&cache_file).unwrap();
        bytes[THUMB_CACHE_HEADER_BYTES + 7] ^= 0xFF;
        fs::write(&cache_file, &bytes).unwrap();
        assert!(load_disk_thumbnail_from(&dir, "test_hand", 32, sig).is_none());

        // Truncated file is rejected cleanly
        fs::write(&cache_file, &bytes[..16]).unwrap();
        assert!(load_disk_thumbnail_from(&dir, "test_hand", 32, sig).is_none());

        // Re-save and verify remove_disk_thumbnails_in cleans up all sizes for this style only,
        // without colliding with similarly-prefixed custom IDs (`custom_1000` vs `custom_1000_1`).
        save_disk_thumbnail_in(&dir, "test_hand", 32, sig, &thumb);
        let other = RgbaImage::new(32, 32);
        save_disk_thumbnail_in(&dir, "other_hand", 32, sig, &other);
        save_disk_thumbnail_in(&dir, "custom_1000", 32, sig, &thumb);
        save_disk_thumbnail_in(&dir, "custom_1000_1", 32, sig, &other);
        remove_disk_thumbnails_in(&dir, "test_hand");
        remove_disk_thumbnails_in(&dir, "custom_1000");
        assert!(load_disk_thumbnail_from(&dir, "test_hand", 32, sig).is_none());
        assert!(load_disk_thumbnail_from(&dir, "other_hand", 32, sig).is_some());
        assert!(load_disk_thumbnail_from(&dir, "custom_1000", 32, sig).is_none());
        assert!(
            load_disk_thumbnail_from(&dir, "custom_1000_1", 32, sig).is_some(),
            "deleting custom_1000 must not remove custom_1000_1 thumbnails"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_manifest_and_path_traversal_and_corrupt_metrics_guards() {
        let cleaned = sanitize_custom_manifest(vec![
            CustomHandMeta { id: "../evil".into(), name: "Bad".into(), ink: 0x112233 },
            CustomHandMeta { id: "laser".into(), name: "Reserved".into(), ink: 0x112233 },
            CustomHandMeta { id: "lavender".into(), name: "Built-in".into(), ink: 0x112233 },
            CustomHandMeta { id: "custom_42".into(), name: "  My\nHand\t1  ".into(), ink: 0xFF112233 },
            CustomHandMeta { id: "custom_42".into(), name: "Duplicate".into(), ink: 0x000000 },
            CustomHandMeta { id: "custom_99".into(), name: "   ".into(), ink: 0x445566 },
        ]);
        assert_eq!(cleaned.len(), 2);
        assert_eq!(cleaned[0].id, "custom_42");
        assert_eq!(cleaned[0].name, "MyHand1");
        assert_eq!(cleaned[0].ink, 0x00112233);
        assert_eq!(cleaned[1].id, "custom_99");
        assert_eq!(cleaned[1].name, "Custom Hand");

        // Path traversal in find_asset_path is rejected.
        assert!(AssetStore::find_asset_path("../Cargo.toml").is_none());
        assert!(AssetStore::find_asset_path("a/../hand_lavender.png").is_none());
        assert!(AssetStore::find_asset_path("").is_none());

        // Thumbnail survives non-finite / inverted metrics without panicking.
        let asset = HandAsset {
            rgba: RgbaImage::from_pixel(64, 64, Rgba([100, 150, 200, 255])),
            metrics: HandMetrics {
                aspect: f32::NAN,
                hand_top: 0.9,
                tip: f32::NAN,
                wrist: 0.1,
                rod_end: f32::INFINITY,
                tip_x: f32::NAN,
                rod_x: f32::NAN,
                hand_min_x: 0.8,
                hand_max_x: 0.2,
            },
        };
        let thumb = asset.thumbnail(48);
        assert_eq!(thumb.dimensions(), (48, 48));

        // Negative cache stays bounded under repeated bogus lookups.
        let mut store = AssetStore::new();
        for i in 0..(MAX_FAILED_STYLES + 20) {
            assert!(store.get_hand(&format!("missing_style_{i}")).is_none());
        }
        assert!(store.failed_styles.len() <= MAX_FAILED_STYLES);
    }

    #[test]
    fn in_memory_thumbnail_cache_is_lru_bounded() {
        let mut store = AssetStore::new();
        let blank = RgbaImage::new(8, 8);
        for i in 0..MAX_THUMBNAIL_CACHE {
            store.insert_thumbnail_cache(format!("custom_{i}"), blank.clone());
        }
        assert_eq!(store.thumbnails.len(), MAX_THUMBNAIL_CACHE);
        assert_eq!(store.thumb_order.len(), MAX_THUMBNAIL_CACHE);

        // Touch custom_0 so custom_1 becomes the LRU victim.
        store.touch_thumb_lru("custom_0");
        store.insert_thumbnail_cache("custom_overflow".into(), blank.clone());

        assert_eq!(store.thumbnails.len(), MAX_THUMBNAIL_CACHE);
        assert_eq!(store.thumb_order.len(), MAX_THUMBNAIL_CACHE);
        assert!(store.thumbnails.contains_key("custom_0"));
        assert!(store.thumbnails.contains_key("custom_overflow"));
        assert!(!store.thumbnails.contains_key("custom_1"));

        // Invalidation removes from both map and LRU order cleanly.
        store.invalidate_cache("custom_0");
        assert!(!store.thumbnails.contains_key("custom_0"));
        assert!(!store.thumb_order.iter().any(|k| k == "custom_0"));
        assert_eq!(store.thumbnails.len(), store.thumb_order.len());
    }
}
