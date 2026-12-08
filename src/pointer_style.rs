use crate::preferences::{hex_rgba, Preferences};
use image::{
    imageops::{self, FilterType},
    ImageReader, RgbaImage,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_LOADED_HAND_CACHE: usize = 4;
/// Reject decompression bombs before allocating full RGBA buffers.
const MAX_DECODE_DIMENSION: u32 = 16_384;
const MAX_DECODE_PIXELS: u64 = 64_000_000;
/// Cap imported custom hands to a sensible Retina-ready dimension on disk & GPU.
const MAX_CUSTOM_HAND_DIMENSION: u32 = 2048;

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
        let search_end = h.min(top + (0.45 * h as f64) as usize);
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
        if min_x >= max_x {
            min_x = 0;
            max_x = w.saturating_sub(1);
        }

        let fh = h as f32;
        let fw = w as f32;
        let hand_min_x = min_x as f32 / fw;
        let hand_max_x = ((max_x + 1).min(w) as f32 / fw).max((hand_min_x + 1.0 / fw).min(1.0));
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
            tip_x: center_row((h - 1).min(top + h / 200)),
            rod_x: center_row(rod_x_row),
            hand_min_x,
            hand_max_x,
        })
    }

    pub fn thumbnail(&self, size: u32) -> RgbaImage {
        let size = size.max(1);
        let iw = self.rgba.width();
        let ih = self.rgba.height();
        if iw == 0 || ih == 0 {
            return RgbaImage::new(size, size);
        }
        let w = iw as f32;
        let h = ih as f32;
        let m = &self.metrics;
        let hand_w = ((m.hand_max_x - m.hand_min_x) * w).max(1.0);
        let hand_h = ((m.wrist - m.hand_top) * h).max(1.0);
        let side = hand_w.max(hand_h) * 1.06;
        let cx = (m.hand_min_x + m.hand_max_x) * 0.5 * w;
        let cy = (m.hand_top + m.wrist) * 0.5 * h;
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
            failed_styles: HashSet::new(),
        }
    }

    pub fn custom_dir() -> PathBuf {
        Preferences::app_data_dir().join("custom_hands")
    }

    fn custom_manifest_path() -> PathBuf {
        Self::custom_dir().join("manifest.json")
    }

    fn load_custom_manifest() -> Vec<CustomHandMeta> {
        fs::read_to_string(Self::custom_manifest_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save_custom_manifest(&self) {
        let dir = Self::custom_dir();
        if let Err(e) = fs::create_dir_all(&dir) {
            log::warn!("Failed to create custom_hands dir: {e}");
            return;
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.custom_hands) {
            let final_path = Self::custom_manifest_path();
            let tmp_path = dir.join("manifest.json.tmp");
            if fs::write(&tmp_path, &json).is_ok() {
                if fs::rename(&tmp_path, &final_path).is_err() {
                    let _ = fs::write(&final_path, &json);
                    let _ = fs::remove_file(&tmp_path);
                }
            }
        }
    }

    /// Clears cached positive & negative lookup state for `style_id`.
    pub fn invalidate_cache(&mut self, style_id: &str) {
        let normalized = normalize_style_id(style_id);
        self.loaded_cache.remove(normalized);
        self.cache_order.retain(|id| id != normalized);
        self.thumbnails.remove(normalized);
        self.failed_styles.remove(normalized);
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
        let mut candidates = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("assets").join(relative));
                candidates.push(dir.join("../Resources").join(relative));
                candidates.push(dir.join(relative));
            }
        }
        candidates.push(PathBuf::from("assets").join(relative));
        candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets").join(relative));
        candidates.into_iter().find(|p| p.exists())
    }

    fn load_hand_image(&self, style_id: &str) -> Option<RgbaImage> {
        if !is_safe_style_id(style_id) {
            return None;
        }
        let custom_path = Self::custom_dir().join(format!("{style_id}.png"));
        let path = if custom_path.exists() {
            custom_path
        } else {
            Self::find_asset_path(&format!("hand_{style_id}.png"))?
        };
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
            self.failed_styles.insert(normalized.to_string());
            return None;
        };
        let Some(metrics) = HandAsset::measure(&rgba) else {
            self.failed_styles.insert(normalized.to_string());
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
            return self.thumbnails.get(normalized);
        }
        if self.failed_styles.contains(normalized) {
            return None;
        }
        let thumb = if let Some(asset) = self.loaded_cache.get(normalized) {
            asset.thumbnail(96)
        } else {
            let Some(rgba) = self.load_hand_image(normalized) else {
                self.failed_styles.insert(normalized.to_string());
                return None;
            };
            let Some(metrics) = HandAsset::measure(&rgba) else {
                self.failed_styles.insert(normalized.to_string());
                return None;
            };
            let asset = HandAsset { rgba, metrics };
            asset.thumbnail(96)
        };
        self.thumbnails.insert(normalized.to_string(), thumb);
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
        let base_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let mut id = format!("custom_{base_ms}");
        let mut suffix = 1u32;
        while self.custom_hands.iter().any(|c| c.id == id) {
            id = format!("custom_{base_ms}_{suffix}");
            suffix += 1;
        }
        let dir = Self::custom_dir();
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let dst = dir.join(format!("{id}.png"));
        img.save(&dst).map_err(|e| e.to_string())?;
        let clean_name = if name.trim().is_empty() {
            src_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Custom Hand")
                .to_string()
        } else {
            name.trim().to_string()
        };
        self.custom_hands.push(CustomHandMeta {
            id: id.clone(),
            name: clean_name,
            ink,
        });
        self.save_custom_manifest();
        self.failed_styles.remove(&id);
        let asset = HandAsset { rgba: img, metrics };
        self.thumbnails.insert(id.clone(), asset.thumbnail(96));
        self.insert_loaded_cache(id.clone(), asset);
        Ok(id)
    }

    pub fn remove_custom_hand(&mut self, id: &str) {
        self.custom_hands.retain(|c| c.id != id);
        self.loaded_cache.remove(id);
        self.cache_order.retain(|x| x != id);
        self.thumbnails.remove(id);
        self.failed_styles.remove(id);
        if is_safe_style_id(id) {
            let _ = fs::remove_file(Self::custom_dir().join(format!("{id}.png")));
        }
        self.save_custom_manifest();
    }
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

/// Decodes a PNG/WebP/JPEG using header sniffing with strict dimension & pixel-count guards.
fn decode_image_bounded(path: &Path) -> Result<RgbaImage, String> {
    let reader = ImageReader::open(path)
        .map_err(|_| "Could not read that image file.".to_string())?
        .with_guessed_format()
        .map_err(|_| "Could not detect the image format.".to_string())?;
    let (w, h) = reader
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
    // Re-open after into_dimensions() consumed the reader.
    let img = ImageReader::open(path)
        .map_err(|_| "Could not read that image file.".to_string())?
        .with_guessed_format()
        .map_err(|_| "Could not detect the image format.".to_string())?
        .decode()
        .map_err(|_| "Could not decode that image file.".to_string())?;
    Ok(img.to_rgba8())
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
}
