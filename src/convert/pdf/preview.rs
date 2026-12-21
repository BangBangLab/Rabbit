//! Rasterize the actual embedded PDF page on demand. Never allocate an
//! all-pages atlas, even when the document has thousands of pages.
use super::*;
use anyhow::{anyhow, ensure};
use hayro::{
    PixmapSettings, RenderCache, RenderSettings, hayro_interpret::InterpreterSettings,
    hayro_syntax::Pdf,
};
use std::sync::Arc;

pub struct Preview {
    pub at: usize,
    pub total: usize,
    pub pixels: Vec<u8>,
    pub width: usize,
    pub height: usize,
}
impl Preview {
    /// Redraw only a known task widget from the committed field value.
    pub(in crate::convert) fn task(&mut self, checked: bool, a: [f32; 2], b: [f32; 2]) {
        use resvg::tiny_skia as sk;
        let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
        let side = (a[0] - b[0]).abs();
        if !side.is_finite() || !(2.0..=180.0).contains(&side) || !x.is_finite() || !y.is_finite() {
            return;
        }
        let Some(mut bitmap) =
            sk::PixmapMut::from_bytes(&mut self.pixels, self.width as u32, self.height as u32)
        else {
            return;
        };
        let mut paint = sk::Paint::default();
        let transform = sk::Transform::identity();
        paint.set_color_rgba8(255, 255, 255, 255);
        if let Some(rect) = sk::Rect::from_xywh(x, y, side, side) {
            bitmap.fill_rect(rect, &paint, transform, None);
        }
        tasks::shape(checked, |[r, g, b], points| {
            let mut outline = sk::PathBuilder::new();
            for (i, &(u, v)) in points.iter().enumerate() {
                let (u, v) = (x + side * u / 16., y + side * v / 16.);
                if i == 0 {
                    outline.move_to(u, v);
                } else {
                    outline.line_to(u, v);
                }
            }
            outline.close();
            paint.set_color_rgba8(r, g, b, 255);
            if let Some(path) = outline.finish() {
                bitmap.fill_path(&path, &paint, sk::FillRule::Winding, transform, None);
            }
        });
    }
    pub fn page(bytes: Arc<Vec<u8>>, at: usize, long_edge: u16) -> Result<Self> {
        let file = Pdf::new(bytes).map_err(|e| anyhow!("无法打开预览：{e:?}"))?;
        Self::rasterize(&file, at, long_edge, InterpreterSettings::default())
    }
    pub(in crate::convert) fn rasterize(
        file: &Pdf,
        at: usize,
        long_edge: u16,
        settings: InterpreterSettings,
    ) -> Result<Self> {
        let total = file.pages().len();
        ensure!(total != 0, "文件没有可显示的页面。");
        let at = at.min(total - 1);
        let page = &file.pages()[at];
        let (w, h) = page.render_dimensions();
        ensure!(
            w.is_finite() && h.is_finite() && w > 0. && h > 0.,
            "页面大小无效。"
        );
        let scale = f32::from(long_edge.clamp(256, 3072)) / w.max(h);
        ensure!((w * scale).min(h * scale) >= 1., "页面过窄，无法预览。");
        let bitmap = hayro::render(
            page,
            &RenderCache::new(),
            &settings,
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: hayro::vello_cpu::color::palette::css::WHITE,
            },
        );
        Ok(Self {
            at,
            total,
            width: bitmap.width() as usize,
            height: bitmap.height() as usize,
            pixels: bitmap.data_as_u8_slice().to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    #[test]
    fn real_pdf_proofs_use_the_saved_bytes_in_each_orientation() {
        let dir = tempfile::tempdir().unwrap();
        let buf = Buffer::new(
            "# 章节一\n\n第一行 $x^2$。\n\n# 章节二\n\n~~~mermaid\nflowchart LR\nA-->B\n~~~\n",
        );
        for (i, paper) in Paper::ALL.into_iter().enumerate() {
            let options = PdfSettings {
                paper,
                landscape: i % 2 == 0,
                header: true,
                chapters: true,
                ..PdfSettings::default()
            };
            let data = compose(&buf, dir.path(), options).unwrap();
            let preview = Preview::page(data.bytes.clone(), 0, 860).unwrap();
            assert_eq!(preview.total, 2);
            assert_eq!(preview.width > preview.height, options.landscape);
            let [w, h] = options.dimensions();
            assert!((preview.width as f32 / preview.height as f32 - w / h).abs() < 0.01);
            assert!(
                preview
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|px| px[0] < 160)
                    .count()
                    > 75
            );
            let last = Preview::page(data.bytes.clone(), 99, 680).unwrap();
            assert_eq!(last.at, 1);
            assert!(
                last.pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|px| px[0] < 160)
                    .count()
                    > 75
            );
            let path = dir.path().join(format!("{}.pdf", paper.name()));
            data.save(&path, None).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), *data.bytes);
            let md = crate::convert::import(&path).unwrap().text;
            assert!(md.contains("第一行") && md.contains("A-->B"), "{md}");
            assert_eq!(
                md.matches("章节一").count(),
                1,
                "header must not become content: {md}"
            );
        }
    }
}
