use crate::preferences::{hex_rgba, Preferences};
use image::{imageops::FilterType, DynamicImage, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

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
                (lo + hi) as f32 / 2.0 / w as f32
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

        let rod_w = counts[(h - 1).min(wrist + h / 50)];
        let last_row = counts.iter().rposition(|&c| c > 0).unwrap_or(h - 1);
        let from = (h - 1).min(wrist + h / 33);
        let handle = (from..h).find(|&y| (counts[y] as f64) > 1.8 * rod_w as f64);
        let rod_end = handle.unwrap_or(last_row).max(wrist + 1).min(h - 1);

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
            max_x = w - 1;
        }

        let fh = h as f32;
        let fw = w as f32;
        Some(HandMetrics {
            aspect: fw / fh,
            hand_top: (top as f32 - 0.004 * fh).max(0.0) / fh,
            tip: top as f32 / fh,
            wrist: wrist as f32 / fh,
            rod_end: rod_end as f32 / fh,
            tip_x: center_row((h - 1).min(top + h / 200)),
            rod_x: center_row((wrist + rod_end) / 2),
            hand_min_x: min_x as f32 / fw,
            hand_max_x: max_x as f32 / fw,
        })
    }

    pub fn thumbnail(&self, size: u32) -> RgbaImage {
        let w = self.rgba.width() as f32;
        let h = self.rgba.height() as f32;
        let m = &self.metrics;
        let hand_w = (m.hand_max_x - m.hand_min_x) * w;
        let hand_h = (m.wrist - m.hand_top) * h;
        let side = hand_w.max(hand_h) * 1.06;
        let cx = (m.hand_min_x + m.hand_max_x) * 0.5 * w;
        let cy = (m.hand_top + m.wrist) * 0.5 * h;
        let x0 = (cx - side * 0.5).max(0.0).floor() as u32;
        let y0 = (cy - side * 0.5).max(0.0).floor() as u32;
        let x1 = ((cx + side * 0.5).min(w).ceil() as u32).max(x0 + 1);
        let y1 = ((cy + side * 0.5).min(h).ceil() as u32).max(y0 + 1);

        let cropped = DynamicImage::ImageRgba8(self.rgba.clone())
            .crop_imm(x0, y0, x1 - x0, y1 - y0)
            .resize_exact(size, size, FilterType::Lanczos3);
        cropped.to_rgba8()
    }
}

pub struct AssetStore {
    custom_hands: Vec<CustomHandMeta>,
    loaded_cache: HashMap<String, HandAsset>,
    thumbnails: HashMap<String, RgbaImage>,
}

impl AssetStore {
    pub fn new() -> Self {
        let custom_hands = Self::load_custom_manifest();
        Self {
            custom_hands,
            loaded_cache: HashMap::new(),
            thumbnails: HashMap::new(),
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
        let _ = fs::create_dir_all(&dir);
        if let Ok(json) = serde_json::to_string_pretty(&self.custom_hands) {
            let _ = fs::write(Self::custom_manifest_path(), json);
        }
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
        let normalized = match id {
            "dot" => "laser",
            "sunny" => "coral",
            other => other,
        };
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
        let custom_path = Self::custom_dir().join(format!("{style_id}.png"));
        let path = if custom_path.exists() {
            custom_path
        } else {
            Self::find_asset_path(&format!("hand_{style_id}.png"))?
        };
        image::open(path).ok().map(|img| img.to_rgba8())
    }

    pub fn get_hand(&mut self, style_id: &str) -> Option<&HandAsset> {
        if style_id == "laser" {
            return None;
        }
        if !self.loaded_cache.contains_key(style_id) {
            let rgba = self.load_hand_image(style_id)?;
            let metrics = HandAsset::measure(&rgba)?;
            if self.loaded_cache.len() >= 4 {
                if let Some(oldest) = self.loaded_cache.keys().next().cloned() {
                    self.loaded_cache.remove(&oldest);
                }
            }
            self.loaded_cache
                .insert(style_id.to_string(), HandAsset { rgba, metrics });
        }
        self.loaded_cache.get(style_id)
    }

    pub fn get_thumbnail(&mut self, style_id: &str) -> Option<&RgbaImage> {
        if style_id == "laser" {
            return None;
        }
        if !self.thumbnails.contains_key(style_id) {
            let thumb = if let Some(asset) = self.loaded_cache.get(style_id) {
                asset.thumbnail(96)
            } else {
                let rgba = self.load_hand_image(style_id)?;
                let metrics = HandAsset::measure(&rgba)?;
                let asset = HandAsset { rgba, metrics };
                asset.thumbnail(96)
            };
            self.thumbnails.insert(style_id.to_string(), thumb);
        }
        self.thumbnails.get(style_id)
    }

    pub fn import_custom_hand(&mut self, src_path: &Path, name: String) -> Result<String, String> {
        let img = image::open(src_path)
            .map_err(|_| "Could not read that image file.".to_string())?
            .to_rgba8();
        let metrics = HandAsset::measure(&img).ok_or_else(|| {
            "Image needs a transparent background with a hand on a thin stick.".to_string()
        })?;
        let ink = dominant_ink_hex(&img);
        let id = format!(
            "custom_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        );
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
        let asset = HandAsset { rgba: img, metrics };
        self.thumbnails.insert(id.clone(), asset.thumbnail(96));
        self.loaded_cache.insert(id.clone(), asset);
        Ok(id)
    }

    pub fn remove_custom_hand(&mut self, id: &str) {
        self.custom_hands.retain(|c| c.id != id);
        self.loaded_cache.remove(id);
        self.thumbnails.remove(id);
        let _ = fs::remove_file(Self::custom_dir().join(format!("{id}.png")));
        self.save_custom_manifest();
    }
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
    fn built_in_count_is_36() {
        assert_eq!(BUILT_IN_HANDS.len(), 36);
    }
}
