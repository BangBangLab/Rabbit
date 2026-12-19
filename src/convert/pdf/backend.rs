//! Emit a paginated display list, annotations, tags and vector graphics.
//! Layout has already assigned all page numbers and internal destinations.
use super::{Draw, Graphic, Ink, LIGHT, LINE, Layout, MARK, contents, outline, structure, tasks};
use anyhow::{Context, Result, anyhow};
use krilla::{
    Document,
    action::LinkAction,
    annotation::{Annotation, LinkAnnotation, Target},
    color::rgb,
    destination::Destination,
    geom::{PathBuilder, Point, Rect, Size, Transform},
    page::PageSettings,
    paint::Fill,
    tagging::{Artifact, ContentTag, NaiveRgbColor, SpanTag, Tag, TagGroup, TextDecorationType},
    text::TextDirection,
};
use krilla_svg::{SurfaceExt, SvgSettings};

impl Layout<'_> {
    pub(super) fn finish(self) -> Result<Vec<u8>> {
        let mut doc = Document::new();
        let mut tags = structure::Tags::new();
        let mut meta = self.metadata;
        if let Some(first) = self.bookmarks.first() {
            meta = meta.title(first.title.clone());
            doc.set_outline(outline(&self.bookmarks));
        }
        doc.set_metadata(meta);
        let fill = |[r, g, b]: Ink| {
            Some(Fill {
                paint: rgb::Color::new(r, g, b).into(),
                ..Default::default()
            })
        };
        let total = self.pages.len();
        let mut checks = Vec::new();
        let destinations = contents::targets(&self.links, &self.bookmarks);
        for (idx, page_draw) in self.pages.into_iter().enumerate() {
            let mut page = doc
                .start_page_with(PageSettings::from_wh(self.page.width, self.page.height).unwrap());
            let mut annotations = std::collections::VecDeque::new();
            for draw in &page_draw {
                if let Draw::Link(rect, i) = draw {
                    let url = &self.links[*i];
                    let target = if url.starts_with('#') {
                        destinations[*i]
                            .map(|b| Target::Destination(Destination::Xyz(b.dest.clone())))
                    } else {
                        Some(Target::Action(LinkAction::new(url.clone()).into()))
                    };
                    annotations.push_back(target.map(|target| {
                        page.add_tagged_annotation(Annotation::new_link(
                            LinkAnnotation::new(*rect, target),
                            Some(url.clone()),
                        ))
                    }));
                }
            }
            let mut surface = page.surface();
            for draw in page_draw {
                match draw {
                    Draw::Structure(op) => tags.step(op),
                    Draw::Task(task) => {
                        let marker = if task.checked { "[x]" } else { "[ ]" };
                        let mut group = TagGroup::new(Tag::Span);
                        group.push(surface.start_tagged(ContentTag::Span(
                            SpanTag::empty().with_actual_text(Some(marker)),
                        )));
                        let scale = task.side / 16.;
                        // A form editor may regenerate a transparent Off
                        // appearance. A static tick underneath would still
                        // be visible after the reader unchecked the box.
                        let paint_tick = !self.page.options.interactive_tasks && task.checked;
                        tasks::shape(paint_tick, |color, outline| {
                            let mut path = PathBuilder::new();
                            for (i, &(x, y)) in outline.iter().enumerate() {
                                let (x, y) = (task.x + x * scale, task.top + y * scale);
                                if i == 0 {
                                    path.move_to(x, y);
                                } else {
                                    path.line_to(x, y);
                                }
                            }
                            path.close();
                            surface.set_fill(fill(color));
                            if let Some(shape) = path.finish() {
                                surface.draw_path(&shape);
                            }
                        });
                        surface.end_tagged();
                        tags.push(group);
                        if self.page.options.interactive_tasks {
                            checks.push((idx, task));
                        }
                    }
                    Draw::Separator(span) => {
                        let marker = if span.is_some() {
                            "---"
                        } else {
                            crate::syntax::PAGE_BREAK
                        };
                        let mut group = TagGroup::new(Tag::Span);
                        group.push(surface.start_tagged(ContentTag::Span(
                            SpanTag::empty().with_actual_text(Some(marker)),
                        )));
                        if let Some((x, y, w)) = span
                            && let Some(box_) = Rect::from_xywh(x, y, w, 0.8)
                        {
                            let mut path = PathBuilder::new();
                            path.push_rect(box_);
                            surface.set_fill(fill(LINE));
                            if let Some(path) = path.finish() {
                                surface.draw_path(&path);
                            }
                        }
                        surface.end_tagged();
                        tags.push(group);
                    }
                    Draw::Text(x, y, s, style) => {
                        let mut group = if style.link.is_some() {
                            TagGroup::new(Tag::Link)
                        } else if style.reference {
                            TagGroup::new(Tag::Reference)
                        } else if style.heading > 0 {
                            TagGroup::new(Tag::Span)
                        } else if style.code {
                            TagGroup::new(Tag::Code)
                        } else if style.highlight
                            || style.rise != 0.
                            || style.strike
                            || style.underline
                        {
                            TagGroup::new(
                                Tag::Span
                                    .with_background_color(
                                        style
                                            .highlight
                                            .then(|| NaiveRgbColor::new(MARK[0], MARK[1], MARK[2])),
                                    )
                                    .with_baseline_shift((style.rise != 0.).then_some(style.rise))
                                    .with_text_decoration_type(if style.underline {
                                        Some(TextDecorationType::Underline)
                                    } else {
                                        style.strike.then_some(TextDecorationType::LineThrough)
                                    }),
                            )
                        } else if style.italic {
                            TagGroup::new(Tag::Em)
                        } else if style.face == 1 && !style.header_cell {
                            TagGroup::new(Tag::Strong)
                        } else {
                            TagGroup::new(Tag::Span)
                        };
                        group.push(surface.start_tagged(ContentTag::Span(SpanTag::empty())));
                        surface.set_fill(fill(style.color));
                        let at = if style.italic {
                            surface.push_transform(&Transform::from_row(1., 0., -0.19, 1., x, y));
                            Point::from_xy(0., 0.)
                        } else {
                            Point::from_xy(x, y)
                        };
                        surface.draw_text(
                            at,
                            self.fonts[style.face].font.clone(),
                            style.size,
                            &s,
                            false,
                            TextDirection::Auto,
                        );
                        if style.italic {
                            surface.pop();
                        }
                        surface.end_tagged();
                        if style.link.is_some()
                            && let Some(Some(id)) = annotations.pop_front()
                        {
                            group.push(id);
                        }
                        tags.push(group);
                    }
                    Draw::ContentsPage(baseline, link) => {
                        if let Some(bookmark) = destinations[link] {
                            let value = bookmark.page.to_string();
                            let size = 10. * self.page.scale;
                            let advance = value
                                .chars()
                                .map(|c| self.fonts[0].advance(c).unwrap_or(1.) * size)
                                .sum::<f32>();
                            surface.start_tagged(ContentTag::Artifact(Artifact::default()));
                            surface.set_fill(fill(LIGHT));
                            surface.draw_text(
                                Point::from_xy(self.page.right - advance, baseline),
                                self.fonts[0].font.clone(),
                                size,
                                &value,
                                false,
                                TextDirection::Auto,
                            );
                            surface.end_tagged();
                        }
                    }
                    Draw::Link(..) => {}
                    Draw::Rect(x, y, w, h, color) => {
                        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
                            surface.start_tagged(ContentTag::Artifact(Artifact::default()));
                            let mut pb = PathBuilder::new();
                            pb.push_rect(rect);
                            surface.set_fill(fill(color));
                            if let Some(path) = pb.finish() {
                                surface.draw_path(&path);
                            }
                            surface.end_tagged();
                        }
                    }
                    Draw::Image(x, y, w, h, img) => {
                        if let Some(size) = Size::from_wh(w, h) {
                            surface.push_transform(&Transform::from_translate(x, y));
                            match img {
                                Graphic::Raster(img, alt) => {
                                    let mut group = TagGroup::new(Tag::Figure(Some(alt.clone())));
                                    group.push(surface.start_tagged(ContentTag::Span(
                                        SpanTag::empty().with_alt_text(Some(&alt)),
                                    )));
                                    surface.draw_image(img, size);
                                    surface.end_tagged();
                                    tags.push(group);
                                }
                                Graphic::Vector(tree, text, math) => {
                                    let mut group = if math {
                                        TagGroup::new(Tag::Formula(Some(text.clone())))
                                    } else {
                                        TagGroup::new(Tag::Figure(Some("Mermaid 图表".into())))
                                    };
                                    group.push(surface.start_tagged(ContentTag::Span(
                                        SpanTag::empty().with_actual_text(Some(&text)),
                                    )));
                                    let drawn = surface.draw_svg(
                                        &tree,
                                        size,
                                        SvgSettings {
                                            embed_text: false,
                                            ..SvgSettings::default()
                                        },
                                    );
                                    surface.end_tagged();
                                    tags.push(group);
                                    drawn.context("无法绘制 PDF 矢量图形")?;
                                }
                            }
                            surface.pop();
                        }
                    }
                }
            }
            if self.page.options.header
                && let Some(first) = self.bookmarks.first()
            {
                let mut width = 0.;
                let mut title = String::new();
                for c in first.title.chars() {
                    width += self.fonts[0].advance(c).unwrap_or(1.) * 8.5;
                    if width > self.page.right - self.page.left - 12. {
                        title.push('…');
                        break;
                    }
                    title.push(c);
                }
                surface.start_tagged(ContentTag::Artifact(Artifact::default()));
                surface.set_fill(fill(LIGHT));
                surface.draw_text(
                    Point::from_xy(self.page.left, self.page.top * 0.55),
                    self.fonts[0].font.clone(),
                    8.5,
                    &title,
                    false,
                    TextDirection::Auto,
                );
                surface.end_tagged();
            }
            if self.page.options.numbers && total > 1 {
                let number = format!("{} / {total}", idx + 1);
                let advance = number
                    .chars()
                    .map(|c| self.fonts[0].advance(c).unwrap_or(1.) * 8.5)
                    .sum::<f32>();
                surface.start_tagged(ContentTag::Artifact(Artifact::default()));
                surface.set_fill(fill(LIGHT));
                surface.draw_text(
                    Point::from_xy(
                        (self.page.width - advance) / 2.,
                        self.page.height - (self.page.height - self.page.bottom) * 0.45,
                    ),
                    self.fonts[0].font.clone(),
                    8.5,
                    &number,
                    false,
                    TextDirection::Auto,
                );
                surface.end_tagged();
            }
            surface.finish();
            page.finish();
        }
        doc.set_tag_tree(tags.tree);
        let bytes = doc.finish().map_err(|e| anyhow!("PDF 写入失败：{e:?}"))?;
        tasks::attach(bytes, checks, self.page.height)
    }
}
