//! Local pictures share the same insertion path as clipboard images.
use crate::app::{
    Rabbit,
    jobs::{Completion, Outcome, guarded},
};
use eframe::egui::ColorImage;
use rabbit_markdown::{
    assets::{self, Scratch},
    buffer::Buffer,
    media,
};
use std::{path::PathBuf, sync::Arc};
impl Rabbit {
    pub(in crate::app) fn pick_picture(&mut self) {
        if !self.interactive {
            return;
        }
        if let Some(path) = self
            .file_dialog()
            .set_title(tr!("插入本地图片"))
            .add_filter(
                tr!("图片"),
                &["jpg", "jpeg", "png", "svg", "bmp", "gif", "webp"],
            )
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

/// Decode and write in private scratch space. Only the original document
/// revision may adopt this resource and replace the clicked URL.
pub(in crate::app) struct PendingImage {
    id: u64,
    revision: u64,
    buffer: Buffer,
    at: usize,
    url: Arc<str>,
}

impl Rabbit {
    pub(in crate::app) fn localize_picture(&mut self, at: usize, url: Arc<str>, data: Arc<[u8]>) {
        let tab = self.tab();
        if tab.saving || tab.reading.is_some() || !tab.edit.buf.writable() {
            self.notice(tr!("请等待文稿读写完成后再保存配图。"));
            return;
        }
        let target = Box::new(PendingImage {
            id: tab.id,
            revision: tab.edit.revision,
            buffer: tab.edit.buf.clone(),
            at,
            url,
        });
        if self.background(move || {
            Completion::Localized(
                target,
                guarded(|| {
                    let png = media::decode_picture(&data)?.png()?;
                    anyhow::ensure!(
                        png.len() <= 32 * 1024 * 1024,
                        tr!("转换后的 PNG 超过 32 MiB，请单独保存图片。")
                    );
                    let dir = assets::scratch()?;
                    let file = assets::store_png(dir.path(), &png)?;
                    Ok((dir, file))
                }),
            )
        }) {
            self.overlays.viewer = None;
            self.notice(tr!("正在准备本地配图…"));
        }
    }

    pub(in crate::app) fn finish_local_picture(
        &mut self,
        target: PendingImage,
        result: Outcome<(Scratch, String)>,
    ) {
        let tab = self.tab_mut();
        if tab.id != target.id
            || tab.saving
            || tab.reading.is_some()
            || tab.edit.revision != target.revision
            || !tab.edit.buf.same(&target.buffer)
            || !tab.edit.buf.writable()
        {
            self.notice(tr!("文稿已变化，未替换图片。请重新选择。"));
            return;
        }
        let (dir, file) = match result {
            Ok(data) => data,
            Err(e) => return self.error(e),
        };
        let mut images = tab.images.clone();
        if let Err(e) = images.attach(dir) {
            return self.error(msg!("无法保存配图。{0}", e));
        }
        if !tab.edit.replace_image_url(target.at, &target.url, &file) {
            self.notice(tr!("找不到原来的图片引用，文稿未修改。"));
            return;
        }
        tab.images = images;
        tab.view.invalidate();
        tab.changed();
        self.notice(tr!("已转为本地图片。保存文稿时会一并保存配图，可撤销。"));
    }
}
