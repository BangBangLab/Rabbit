//! Scale raster pictures, equations and diagrams for lines and block figures.
use super::{Draw, Item, Layout, Lines, Run};
use crate::media::{self, Artwork};
use anyhow::Result;
use krilla::image::Image;
use resvg::usvg;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) enum VectorKind {
    Formula,
    Mermaid,
    OpenUi,
}

#[derive(Clone)]
pub(super) enum Graphic {
    Raster(Image, String),
    Vector(Arc<usvg::Tree>, String, VectorKind),
}
pub(super) struct Picture {
    graphic: Graphic,
    size: [f32; 2],
    baseline: f32,
}
impl Picture {
    pub(super) fn raster(art: Artwork, alt: String) -> Self {
        Self {
            graphic: Graphic::Raster(Image::from_rgba8(art.pixels, art.width, art.height), alt),
            size: art.size,
            baseline: art.baseline,
        }
    }
    fn svg(svg: &str, alt: String, kind: VectorKind, baseline: Option<f32>) -> Result<Self> {
        let tree = Arc::new(media::vector(svg)?);
        let size = [tree.size().width(), tree.size().height()];
        Ok(Self {
            graphic: Graphic::Vector(tree, alt, kind),
            size,
            baseline: baseline.unwrap_or(size[1]).clamp(0., size[1]),
        })
    }
    pub(super) fn formula(tex: &str, display: bool) -> Result<Self> {
        let (svg, baseline) = media::math_svg(tex, display, false)?;
        Self::svg(
            &svg,
            media::math_markup(tex, display),
            VectorKind::Formula,
            Some(baseline),
        )
    }
    pub(super) fn diagram(s: &str) -> Result<Self> {
        Self::svg(
            &media::mermaid_svg(s, false)?,
            media::diagram_markup(s),
            VectorKind::Mermaid,
            None,
        )
    }
    pub(super) fn openui(s: &str) -> Result<Self> {
        Self::svg(
            &media::openui_svg(s, false)?,
            media::openui_markup(s),
            VectorKind::OpenUi,
            None,
        )
    }
}

impl Lines {
    pub(super) fn art(&mut self, art: Picture, max_height: f32, factor: f32) {
        let [nw, nh] = art.size;
        let factor = factor.min(self.max / nw).min(max_height / nh);
        let (w, h) = (nw * factor, nh * factor);
        let baseline = (art.baseline * factor).min(h);
        let image = art.graphic;
        self.reserve(w, '\u{fffc}', '\u{fffc}', false, false);
        let line = self.line();
        line.ascent = line.ascent.max(baseline);
        line.descent = line.descent.max(h - baseline);
        line.runs.push(Run {
            width: w,
            item: Item::Image(image, h, baseline),
        });
        line.width += w;
    }
}

impl Layout<'_> {
    pub(super) fn figure(&mut self, result: Result<Picture>, alt: &str, x: f32) {
        match result {
            Ok(img) => {
                let [w, h] = img.size;
                let scale = ((self.page.right - x) / w)
                    .min(self.page.max_figure_height() / h)
                    .min(0.82);
                let (w, h) = (w * scale, h * scale);
                self.fit(h + 16.);
                self.draw(Draw::Image(
                    x + (self.page.right - x - w) * 0.5,
                    self.y + 5.,
                    w,
                    h,
                    img.graphic,
                ));
                self.y += h + 16.;
            }
            Err(e) => {
                self.notes.push(e.to_string());
                self.code(alt, x, "");
            }
        }
    }
}
