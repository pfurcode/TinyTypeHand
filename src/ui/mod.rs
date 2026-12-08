pub mod settings;
pub mod toolbar;

use crate::pointer_style::AssetStore;
use egui::{ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;

pub struct ThumbCache {
    textures: HashMap<String, TextureHandle>,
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
            let rgba = store.get_thumbnail(style_id)?;
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color_img = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            let handle = ctx.load_texture(
                format!("thumb_{style_id}"),
                color_img,
                TextureOptions::LINEAR,
            );
            self.textures.insert(style_id.to_string(), handle);
        }
        self.textures.get(style_id)
    }

    pub fn clear(&mut self) {
        self.textures.clear();
    }
}
