//! Convert inline styles, links and graphics to runs and position their baselines.
use super::{Draw, Item, Layout, Line, Lines, MARK, PURPLE, SOFT, Style, graphics::Picture};
use crate::{convert::safe_link, media};
use krilla::geom::Rect;
use md2star_rs::ast::{self, Inline};

impl Layout<'_> {
    pub(super) fn inlines(&mut self, lines: &mut Lines, inlines: &[Inline], mut st: Style) {
        for el in inlines {
            match el {
                Inline::Text(s) => self.text(lines, s, st),
                Inline::Emph(x) => self.inlines(lines, x, Style { italic: true, ..st }),
                Inline::Strong(x) => self.inlines(
                    lines,
                    x,
                    Style {
                        face: 1,
                        header_cell: false,
                        ..st
                    },
                ),
                Inline::Strikeout(x) => self.inlines(lines, x, Style { strike: true, ..st }),
                Inline::Superscript(x) | Inline::Subscript(x) | Inline::InlineNote(x) => self
                    .inlines(
                        lines,
                        x,
                        Style {
                            size: (st.size * 0.74).max(5.),
                            rise: st.rise
                                + st.size
                                    * if matches!(el, Inline::Subscript(_)) {
                                        -0.21
                                    } else {
                                        0.36
                                    },
                            ..st
                        },
                    ),
                Inline::Code(s) => self.text(
                    lines,
                    s,
                    Style {
                        face: 2,
                        size: st.size * 0.94,
                        code: true,
                        color: PURPLE,
                        ..st
                    },
                ),
                Inline::Link { text, url, .. } => {
                    let link = if safe_link(url) {
                        self.links.push(url.strip_prefix('#').map_or_else(
                            || url.clone(),
                            |s| format!("#{}", crate::syntax::decode_fragment(s)),
                        ));
                        Some(self.links.len() - 1)
                    } else {
                        None
                    };
                    self.inlines(
                        lines,
                        text,
                        Style {
                            color: PURPLE,
                            link,
                            ..st
                        },
                    );
                }
                Inline::Math { display, tex } => match Picture::formula(tex, *display) {
                    Ok(a) => lines.art(a, self.page.max_figure_height().min(240.), st.size / 16.),
                    Err(e) => {
                        self.notes.push(e.to_string());
                        self.text(lines, tex, Style { face: 2, ..st });
                    }
                },
                Inline::Image(i) => match media::picture(&i.src, self.base) {
                    Ok(a) => lines.art(
                        Picture::raster(a, i.alt_text()),
                        self.page.max_figure_height().min(300.),
                        0.75,
                    ),
                    Err(e) => {
                        self.notes.push(e.to_string());
                        self.text(lines, &i.alt_text(), st);
                    }
                },
                Inline::Cite(c) => self.text(lines, &ast::cite_text(c), st),
                Inline::FootnoteRef(s) => self.text(
                    lines,
                    &format!("[{s}]"),
                    Style {
                        size: st.size * 0.8,
                        color: PURPLE,
                        reference: true,
                        ..st
                    },
                ),
                Inline::HardBreak => lines.newline(),
                Inline::SoftBreak => self.text(lines, " ", st),
                Inline::RawHtml(s) if s.starts_with("<br") => lines.newline(),
                Inline::RawHtml(s) if s == "<mark>" || s == "</mark>" => {
                    st.highlight = s == "<mark>"
                }
                Inline::RawHtml(s) if s == "<u>" || s == "</u>" => st.underline = s == "<u>",
                Inline::RawHtml(_) => {}
            }
        }
    }
    pub(super) fn place(&mut self, line: &Line, mut x: f32, top: f32) {
        let base = top + (line.height() - line.ascent - line.descent) * 0.5 + line.ascent;
        for run in &line.runs {
            match &run.item {
                Item::Text(s, style) => {
                    let base = base - style.rise;
                    if style.code || style.highlight {
                        self.draw(Draw::Rect(
                            x,
                            base - style.size,
                            run.width,
                            style.size * 1.32,
                            if style.highlight { MARK } else { SOFT },
                        ));
                    }
                    self.draw(Draw::Text(x, base, s.clone(), *style));
                    if let Some(link) = style.link
                        && let Some(r) =
                            Rect::from_xywh(x, base - style.size, run.width, style.size * 1.3)
                    {
                        self.draw(Draw::Link(r, link));
                        if !style.toc {
                            self.draw(Draw::Rect(x, base + 1.8, run.width, 0.55, style.color));
                        }
                    }
                    if style.strike {
                        self.draw(Draw::Rect(
                            x,
                            base - style.size * 0.33,
                            run.width,
                            0.55,
                            style.color,
                        ));
                    }
                    if style.underline && style.link.is_none() {
                        self.draw(Draw::Rect(x, base + 1.6, run.width, 0.55, style.color));
                    }
                }
                Item::Image(image, h, bl) => {
                    self.draw(Draw::Image(x, base - bl, run.width, *h, image.clone()))
                }
            }
            x += run.width;
        }
    }
}
