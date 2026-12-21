//! Source lines and fenced code share the same syntax coloring and byte map.
use super::*;
impl Engine<'_> {
    pub(super) fn raw(
        &mut self,
        l: &Line,
        row: &mut Row,
        source: bool,
        block: Option<&syntax::Block>,
    ) {
        let t = self.theme;
        let z = self.zoom;
        let size = if source { 15. } else { 14.5 } * z;
        let height = size * 1.61;
        let x = if source { 0. } else { 15. * z };
        let mut job = LayoutJob {
            keep_trailing_whitespace: true,
            ..Default::default()
        };
        job.wrap.max_width = (self.width - 2. * x).max(24.);
        let mut fmt = TextFormat {
            font_id: mono(size),
            color: t.text,
            line_height: Some(height),
            ..Default::default()
        };
        let mut emit = |s: &str, c: Color32| {
            fmt.color = c;
            job.append(s, 0., fmt.clone());
        };
        if let Some(b) = block.filter(|b| {
            matches!(
                b.kind,
                BlockKind::Code(_)
                    | BlockKind::Math
                    | BlockKind::Mermaid
                    | BlockKind::OpenUi
                    | BlockKind::HtmlTable
            )
        }) {
            self.code.highlight(self.edit, b, l, t, &mut emit);
        } else {
            let lead = syntax::lead(&l.text);
            if matches!(lead.kind, Prefix::Heading(_)) {
                emit(&l.text, t.accent);
            } else if matches!(lead.kind, Prefix::Quote) {
                emit(&l.text, t.ok);
            } else {
                let mut j = 0;
                for (i, c) in l.text.char_indices() {
                    if "#*>$[`]~_".contains(c) {
                        if i > j {
                            emit(&l.text[j..i], t.text);
                        }
                        emit(&l.text[i..i + c.len_utf8()], t.accent);
                        j = i + c.len_utf8();
                    }
                }
                if j < l.text.len() {
                    emit(&l.text[j..], t.text);
                }
            }
        }
        if job.sections.is_empty() {
            job.append("", 0., fmt);
        }
        let text = self.p.layout_job(job);
        let stops = l
            .text
            .char_indices()
            .map(|(i, _)| l.start + i)
            .chain([l.end])
            .collect();
        row.height = text.size().y.max(height);
        row.texts.push(Mapped {
            at: vec2(x, 0.),
            text,
            stops,
            span: l.start..l.end,
        });
        if source && self.reveal.is_some_and(|p| l.contains(p)) {
            row.background(bounds(-4., 0., self.width + 8., row.height), 3, t.code_bg);
        }
    }

    pub(super) fn code(&mut self, l: &Line, row: &mut Row, b: &syntax::Block) {
        let z = self.zoom;
        let t = self.theme;
        let folded = self.edit.navigation.code_folded(b);
        let opened = !folded && self.active(b.start, b.next.saturating_sub(1))
            || !b.closed
            || matches!(
                b.kind,
                BlockKind::Math | BlockKind::Mermaid | BlockKind::OpenUi | BlockKind::HtmlTable
            );
        let first = l.start == b.start;
        let last = l.next == b.next && b.closed;
        if folded {
            row.next = b.next;
            row.last = b.next == self.edit.buf.len()
                && self.edit.buf.byte(b.next.saturating_sub(1)) != Some(b'\n');
        }
        if first && !opened {
            let lang = if let BlockKind::Code(language) = &b.kind {
                language.as_ref()
            } else {
                ""
            };
            row.height = 34. * z;
            let name = syntax::code::language(lang)
                .filter(|l| !l.tag.is_empty())
                .map_or(
                    if lang.is_empty() {
                        tr!("代码语言")
                    } else {
                        lang
                    },
                    |l| tr!(l.name),
                );
            let mut name = name.chars().take(18).collect::<String>();
            let available = (self.width - 90. * z).max(10.);
            let width = loop {
                let w = self
                    .p
                    .layout_no_wrap(name.clone(), bold(12.5 * z), t.muted)
                    .size()
                    .x;
                if w <= available || name.pop().is_none() {
                    break w;
                }
            };
            row.label(15. * z, 17. * z, name, bold(12.5 * z), t.muted);
            row.paint.push(Paint::Icon(
                pos2(26. * z + width, 17. * z),
                if folded {
                    ph::CARET_RIGHT
                } else {
                    ph::CARET_DOWN
                },
                13. * z,
                if folded { t.accent } else { t.muted },
            ));
            let split = 16. * z + width;
            let end = 39. * z + width;
            row.target(
                bounds(6. * z, 0., split - 6. * z, row.height),
                Action::Language(b.start),
                crate::app::Cmd::Language.tip(tr!("选择代码语言")),
            );
            row.target(
                bounds(split, 0., end - split, row.height),
                Action::FoldCode(b.start),
                if folded {
                    tr!("展开代码块")
                } else {
                    tr!("折叠代码块")
                },
            );
            row.target(
                bounds(end, 0., self.width - 42. * z - end, row.height),
                Action::Edit(b.start),
                tr!("编辑代码块"),
            );
        } else if last && !opened {
            row.height = 12. * z;
            row.target(
                bounds(0., 0., self.width, row.height),
                Action::Edit(l.start),
                tr!("编辑代码块"),
            );
        } else {
            self.raw(l, row, false, Some(b));
            if first {
                row.height += 9. * z;
                row.texts[0].at.y = 9. * z;
            }
            if last {
                row.height += 9. * z;
            }
        }
        let h = row.height;
        row.background(
            bounds(0., 0., self.width, h),
            if !folded && (first || last) { 7 } else { 0 },
            t.code_bg,
        );
        if !folded && (first || last) {
            row.background(
                bounds(0., if first { h * 0.5 } else { 0. }, self.width, h * 0.5),
                0,
                t.code_bg,
            );
        }
        if first {
            if opened
                && self.width > 180. * z
                && matches!(b.kind, BlockKind::Code(_))
                && row
                    .texts
                    .first()
                    .is_some_and(|m| m.text.size().x + 98. * z < self.width)
            {
                let area = bounds(self.width - 69. * z, (h - 28. * z) * 0.5, 30. * z, 28. * z);
                row.paint
                    .push(Paint::Icon(area.center(), ph::CODE, 17. * z, t.muted));
                row.target(
                    area,
                    Action::Language(b.start),
                    crate::app::Cmd::Language.tip(tr!("选择代码语言")),
                );
            }
            let copy = bounds(self.width - 37. * z, (h - 28. * z) * 0.5, 32. * z, 28. * z);
            row.paint
                .push(Paint::Icon(copy.center(), ph::COPY, 16. * z, t.muted));
            row.target(copy, Action::Copy(b.body.clone()), tr!("复制代码"));
        }
        if last || folded {
            row.height += 5. * z;
            if b.body.len() <= 96 * 1024
                && matches!(
                    b.kind,
                    BlockKind::Math | BlockKind::Mermaid | BlockKind::OpenUi
                )
            {
                self.picture(row, self.art_key(b), None, "");
            } else if matches!(b.kind, BlockKind::HtmlTable) && b.body.len() <= 128 * 1024 {
                self.html_table_preview(row, b);
            }
        }
    }
}
/// One cache per layout pass. Scrolling forward carries lexical state in
/// O(1). A random jump scans a bounded prefix once, storing line starts for
/// the reverse pass that fills the top of the viewport.
#[derive(Default)]
pub(in crate::app) struct CodeContext {
    block: Option<usize>,
    grammar: code::Grammar,
    next: usize,
    state: code::State,
    prior: Vec<(usize, code::State)>,
}
impl CodeContext {
    fn highlight(
        &mut self,
        edit: &Editor,
        b: &syntax::Block,
        l: &Line,
        palette: Palette,
        emit: &mut impl FnMut(&str, Color32),
    ) {
        if self.block != Some(b.start) {
            self.block = Some(b.start);
            self.grammar = match &b.kind {
                BlockKind::Code(tag) => code::grammar(tag),
                BlockKind::Mermaid => code::Grammar::Mermaid,
                BlockKind::OpenUi => code::Grammar::OpenUi,
                BlockKind::HtmlTable => code::Grammar::Markup,
                BlockKind::Math => code::Grammar::Tex,
                _ => return,
            };
            self.next = b.body.start;
            self.state = code::State::Normal;
            self.prior.clear();
        }
        if !matches!(b.kind, BlockKind::Math) && !b.body.contains(&l.start) {
            emit(&l.text, palette.minor);
            return;
        }
        if l.start != self.next {
            self.state = if let Ok(i) = self.prior.binary_search_by_key(&l.start, |e| e.0) {
                self.prior[i].1
            } else {
                self.prior.clear();
                let mut state = code::State::Normal;
                if b.body.start < l.start {
                    let from = edit
                        .buf
                        .line_start(l.start.saturating_sub(12 * 1024))
                        .max(b.body.start);
                    let prior = edit.buf.text(from..l.start);
                    let mut offset = from;
                    for line in prior.split_inclusive('\n') {
                        self.prior.push((offset, state));
                        code::scan(
                            self.grammar,
                            line.trim_end_matches(['\n', '\r']),
                            &mut state,
                            |_, _| {},
                        );
                        offset += line.len();
                    }
                }
                state
            };
        }
        self.next = l.next;
        code::scan(self.grammar, &l.text, &mut self.state, |tone, s| {
            emit(s, rgb(tone.ink(palette.dark)));
        });
    }
}
