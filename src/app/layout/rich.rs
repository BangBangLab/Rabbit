//! Compose styled text, links, inline media and the source offset map.
use super::*;
impl Engine<'_> {
    pub(super) fn rich(&mut self, row: &mut Row, spec: TextSpec<'_>) -> f32 {
        let TextSpec {
            content,
            offset,
            pos,
            width,
            format,
            marks,
            table_cell,
        } = spec;
        let t = self.theme;
        let mut job = LayoutJob::default();
        job.wrap.max_width = width;
        job.keep_trailing_whitespace = true;
        let mut stops = vec![offset];
        let mut boundaries = vec![0, content.len()];
        for m in marks {
            boundaries.extend([m.whole.start, m.inner.start, m.inner.end, m.whole.end]);
        }
        boundaries.sort_unstable();
        boundaries.dedup();
        let mut skip_until = 0;
        let mut embeds = vec![];
        let mut links = vec![];
        let mut cursor = 0;
        let mut active = Vec::<&syntax::Mark>::new();
        for pair in boundaries.windows(2) {
            let lo = pair[0];
            let hi = pair[1];
            if lo < skip_until {
                continue;
            }
            let mut fmt = format.clone();
            let mut hide = false;
            let mut art = None;
            let mut literal = None;
            active.retain(|m| m.whole.end > lo);
            while cursor < marks.len() && marks[cursor].whole.start <= lo {
                if marks[cursor].whole.end > lo {
                    active.push(&marks[cursor]);
                }
                cursor += 1;
            }
            for &m in &active {
                let whole = offset + m.whole.start..offset + m.whole.end;
                let editing = self.active(whole.start, whole.end);
                if !editing && let MarkStyle::Literal(value) = &m.style {
                    literal = Some((value, whole.end));
                    skip_until = m.whole.end;
                    continue;
                }
                if !editing && lo == m.whole.start {
                    let key = match &m.style {
                        MarkStyle::Math { display } => Some(ArtKey::Math(
                            if table_cell {
                                syntax::unescape_table_math(&content[m.inner.clone()])
                            } else {
                                content[m.inner.clone()].to_owned()
                            },
                            *display,
                            t.dark,
                        )),
                        MarkStyle::Image(url) => Some(ArtKey::picture(url, self.base)),
                        _ => None,
                    };
                    if let Some(key) = key {
                        let status = self.media.get(key.clone());
                        if let Status::Ready(tex) = status {
                            art = Some((tex, whole, m.inner.start, key));
                            skip_until = m.whole.end;
                            break;
                        }
                        if let ArtKey::Remote(url) = &key {
                            let hint = match status {
                                Status::Blocked => tr!("已暂停"),
                                Status::Error(_) => tr!("加载失败"),
                                _ => tr!("加载中…"),
                            };
                            let alt = content[m.inner.clone()].trim();
                            let title = if alt.is_empty() {
                                tr!("远程图片")
                            } else {
                                alt
                            };
                            let title = format!(
                                "〔{} · {hint}〕",
                                title.chars().take(48).collect::<String>()
                            );
                            fmt.color = t.accent;
                            fmt.background = t.code_bg;
                            fmt.background_corner_radius = 4.into();
                            let n = title.chars().count();
                            *stops.last_mut().unwrap() = whole.start;
                            job.append(&title, 0., fmt.clone());
                            // Map the entire chip to the original image span, including
                            // the first glyph, even if the Markdown has empty alt text.
                            stops.extend(std::iter::repeat_n(whole.end, n));
                            let tip = msg!(
                                "{0}\n点击编辑源码，Ctrl + 点击查看选项",
                                crate::app::remote::host(url)
                            );
                            links.push((
                                whole,
                                Action::Media(offset + m.inner.start, Arc::new(key)),
                                tip,
                            ));
                            skip_until = m.whole.end;
                            hide = true;
                            break;
                        }
                    }
                }
                if !m.inner.contains(&lo) {
                    let math = matches!(m.style, MarkStyle::Math { .. })
                        || matches!(m.style, MarkStyle::Image(_)) && m.inner.is_empty();
                    if editing || math {
                        fmt.color = t.muted;
                    } else {
                        hide = true;
                    }
                    continue;
                }
                match &m.style {
                    MarkStyle::Bold => fmt.font_id = bold(fmt.font_id.size),
                    MarkStyle::Italic => fmt.italics = true,
                    MarkStyle::Underline => fmt.underline = Stroke::new(1., fmt.color),
                    MarkStyle::Strike => fmt.strikethrough = Stroke::new(1., fmt.color),
                    MarkStyle::Superscript | MarkStyle::Subscript => {
                        fmt.font_id.size = format.font_id.size * 0.72;
                        fmt.valign = if m.style == MarkStyle::Superscript {
                            Align::Min
                        } else {
                            Align::Max
                        };
                    }
                    MarkStyle::Highlight => {
                        fmt.background = if t.dark { rgb(0x615928) } else { rgb(0xffefac) }
                    }
                    MarkStyle::Code | MarkStyle::Math { .. } => {
                        fmt.font_id = mono(fmt.font_id.size * 0.96);
                        fmt.color = t.code;
                        fmt.background = t.code_bg;
                        fmt.background_corner_radius = 4.into();
                        fmt.background_margin = Margin::symmetric(3, 0);
                    }
                    MarkStyle::Footnote(id) => {
                        fmt.color = t.accent;
                        fmt.font_id = bold(format.font_id.size * 0.74);
                        fmt.valign = Align::Min;
                        fmt.background = t.selected;
                        fmt.background_corner_radius = 4.into();
                        fmt.background_margin = Margin::symmetric(2, 0);
                        if lo == m.inner.start
                            && let Some((at, note)) = self.edit.syntax.footnote(id.as_str())
                        {
                            links.push((
                                offset + m.inner.start..offset + m.inner.end,
                                Action::Jump(*at),
                                msg!("{0}\nCtrl + 点击跳至脚注", note),
                            ));
                        }
                    }
                    MarkStyle::Link(url) | MarkStyle::Image(url) => {
                        fmt.color = t.accent;
                        fmt.underline = Stroke::new(0.65, t.marker);
                        if lo == m.inner.start && matches!(m.style, MarkStyle::Link(_)) {
                            links.push((
                                offset + m.inner.start..offset + m.inner.end,
                                Action::Link(url.clone()),
                                msg!("Ctrl + 点击打开  {0}", url),
                            ));
                        }
                    }
                    _ => {}
                }
            }
            if let Some((tex, range, inner, key)) = art {
                let mut placeholder = fmt;
                placeholder.font_id = font(12. * self.zoom);
                placeholder.color = Color32::TRANSPARENT;
                let advance = (self
                    .p
                    .layout_no_wrap("\u{00a0}".repeat(16), placeholder.font_id.clone(), t.text)
                    .size()
                    .x
                    / 16.)
                    .max(1.);
                let max_count = (((width - 0.5) / advance).floor().max(1.) as usize).min(1500);
                let max_w = (max_count as f32 * advance - 3.)
                    .max(1.)
                    .min((width - 3.).max(1.));
                let size = tex.fit(format.font_id.size / 16.5, vec2(max_w, 130. * self.zoom));
                placeholder.line_height =
                    Some((size.y + 6. * self.zoom).max(format.line_height.unwrap_or_default()));
                if !job.text.is_empty()
                    && !job.text.ends_with(|c: char| {
                        c == '\n'
                            || (c.is_whitespace()
                                && !matches!(c, '\u{00a0}' | '\u{2007}' | '\u{202f}'))
                    })
                {
                    let mut brk = placeholder.clone();
                    brk.line_height = format.line_height;
                    job.append("\u{2009}", 0., brk);
                    stops.push(range.start);
                }
                let index = stops.len() - 1;
                *stops.last_mut().unwrap() = range.start;
                // A run of non-breaking spaces reserves the formula's advance.
                // epaint applies letter-spacing *before* a cluster, so using
                // one widely spaced glyph would put its caret at the far edge.
                let count = (((size.x + 3.) / advance).ceil() as usize).clamp(1, max_count);
                job.append(&"\u{00a0}".repeat(count), 0., placeholder);
                stops.extend(std::iter::repeat_n(range.start, count - 1));
                stops.push(range.end);
                embeds.push((index, tex, size, offset + inner, key));
                continue;
            }
            if hide {
                continue;
            }
            if let Some((value, end)) = literal {
                if stops.len() == 1 {
                    stops[0] = offset + lo;
                }
                job.append(value, 0., fmt);
                stops.extend(std::iter::repeat_n(end, value.chars().count()));
                continue;
            }
            let part = &content[lo..hi];
            if stops.len() == 1 {
                *stops.last_mut().unwrap() = offset + lo;
            }
            job.append(part, 0., fmt);
            stops.extend(
                part.char_indices()
                    .map(|(i, c)| offset + lo + i + c.len_utf8()),
            );
        }
        if job.sections.is_empty() {
            job.append("", 0., format.clone());
        }
        let text = self.p.layout_job(job);
        let h = text.size().y;
        let mapped = Mapped {
            at: pos,
            text,
            stops,
            span: offset..offset + content.len(),
        };
        for (idx, tex, size, byte, key) in embeds {
            let caret = mapped
                .text
                .pos_from_cursor(CCursor {
                    index: CharIndex(idx),
                    prefer_next_row: true,
                })
                .translate(pos);
            let base = (tex.baseline * size.y / tex.size.y).clamp(0., size.y);
            let y = (caret.center().y + format.font_id.size * 0.33 - base)
                .clamp(caret.top(), (caret.bottom() - size.y).max(caret.top()));
            let x = (caret.left() + 1.5).min((pos.x + width - size.x).max(pos.x));
            let r = Rect::from_min_size(pos2(x, y), size);
            row.paint.push(Paint::Image(r, tex));
            row.target(
                r.expand(3.),
                Action::Media(byte, Arc::new(key)),
                tr!("点击编辑源码，Ctrl + 点击放大查看"),
            );
        }
        for (range, action, tip) in links {
            mapped.spans(range, |rect| row.target(rect, action.clone(), tip.clone()));
        }
        row.texts.push(mapped);
        h
    }
}
