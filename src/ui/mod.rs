pub mod settings;
pub mod theme;
pub mod toolbar;
pub mod tutorial;

use crate::pointer_style::AssetStore;
use egui::{ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;

/// Caches egui thumbnail textures by pointer style ID, also memoizing failed
/// loads (`None`) so missing or corrupted custom images are not retried from
/// disk on every frame.
pub struct ThumbCache {
    textures: HashMap<String, Option<TextureHandle>>,
}

impl Default for ThumbCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ThumbCache {
    pub fn new() -> Self {
        Self {
            textures: HashMap::new(),
        }
    }

    pub fn get_or_load(
        &mut self,
        ctx: &egui::Context,
        store: &mut AssetStore,
        style_id: &str,
    ) -> Option<&TextureHandle> {
        if style_id == "laser" {
            return None;
        }
        if !self.textures.contains_key(style_id) {
            let entry = store.get_thumbnail(style_id).map(|rgba| {
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color_img = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                ctx.load_texture(
                    format!("thumb_{style_id}"),
                    color_img,
                    TextureOptions::LINEAR,
                )
            });
            self.textures.insert(style_id.to_string(), entry);
        }
        self.textures.get(style_id).and_then(|opt| opt.as_ref())
    }

    /// Drops a single cached entry (or failed-load marker), e.g. after removing
    /// or re-importing a custom hand style.
    pub fn invalidate(&mut self, style_id: &str) {
        self.textures.remove(style_id);
    }

    /// Drops cached entries whose style IDs are no longer present in `valid_ids`.
    pub fn retain_styles(&mut self, valid_ids: &[String]) {
        self.textures
            .retain(|id, _| valid_ids.iter().any(|valid| valid == id));
    }

    /// Returns `true` if loading `style_id` previously failed and is memoized.
    pub fn is_failed(&self, style_id: &str) -> bool {
        matches!(self.textures.get(style_id), Some(None))
    }

    /// Number of successfully loaded textures currently in the cache.
    pub fn cached_count(&self) -> usize {
        self.textures.values().filter(|v| v.is_some()).count()
    }

    pub fn clear(&mut self) {
        self.textures.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_cache_default_is_empty() {
        let cache = ThumbCache::default();
        assert_eq!(cache.cached_count(), 0);
        assert!(!cache.is_failed("missing"));
    }

    #[test]
    fn thumb_cache_memoizes_failed_loads_and_invalidates() {
        let mut cache = ThumbCache::new();
        let ctx = egui::Context::default();
        let mut store = AssetStore::new();

        // Laser never caches as failed or loaded.
        assert!(cache.get_or_load(&ctx, &mut store, "laser").is_none());
        assert!(!cache.is_failed("laser"));

        // Non-existent style records a failed marker so disk isn't retried every frame.
        assert!(cache
            .get_or_load(&ctx, &mut store, "__nonexistent_style_xyz__")
            .is_none());
        assert!(cache.is_failed("__nonexistent_style_xyz__"));
        assert_eq!(cache.cached_count(), 0);

        // Invalidate removes the failure marker.
        cache.invalidate("__nonexistent_style_xyz__");
        assert!(!cache.is_failed("__nonexistent_style_xyz__"));
    }

    #[test]
    fn thumb_cache_loads_builtin_and_retains_valid_styles() {
        let mut cache = ThumbCache::new();
        let ctx = egui::Context::default();
        let mut store = AssetStore::new();

        assert!(cache.get_or_load(&ctx, &mut store, "lavender").is_some());
        assert_eq!(cache.cached_count(), 1);
        assert!(!cache.is_failed("lavender"));

        cache.retain_styles(&["lavender".to_string()]);
        assert_eq!(cache.cached_count(), 1);

        cache.retain_styles(&["robot".to_string()]);
        assert_eq!(cache.cached_count(), 0);
    }
}
