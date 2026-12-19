//! Local pictures share the same insertion path as clipboard images.
use crate::app::{Rabbit, jobs::guarded};
use eframe::egui::ColorImage;
use rabbit_markdown::media;
use std::{path::PathBuf, sync::Arc};
impl Rabbit {
    pub(in crate::app) fn pick_picture(&mut self) {
        if !self.interactive {
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .set_title("插入本地图片")
            .add_filter("图片", &["jpg", "jpeg", "png", "svg", "bmp", "gif", "webp"])
            .pick_file()
        {
            self.insert_picture(path);
        }
    }
    pub(in crate::app) fn insert_picture(&mut self, path: PathBuf) {
        let label = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let result = guarded(|| {
            let art = media::local_picture(&path)?;
            self.tab_mut().insert_image(&art.png()?, &label)
        });
        if let Err(e) = result {
            self.error(e);
        }
    }
    pub(in crate::app) fn paste_picture(&mut self, img: Arc<ColorImage>) {
        let result = guarded(|| {
            let pixels = img
                .pixels()
                .iter()
                .flat_map(|p| p.to_srgba_unmultiplied())
                .collect();
            let art = media::Artwork {
                pixels,
                width: img.width() as u32,
                height: img.height() as u32,
                size: [img.width() as f32, img.height() as f32],
                baseline: 0.,
            };
            self.tab_mut().insert_image(&art.png()?, "图片")
        });
        if let Err(e) = result {
            self.error(e);
        }
    }
}
