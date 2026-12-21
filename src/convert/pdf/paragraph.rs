//! Paginate logical paragraphs and highlighted code without splitting short runs.
use super::{Draw, Layout, Line, Lines, SOFT, Style};
use md2star_rs::ast::Inline;

impl Layout<'_> {
    pub(super) fn paragraph(&mut self, content: &[Inline], x: f32, mut style: Style, quote: bool) {
        style.size *= self.page.scale;
        let mut lines = Lines::new(self.page.right - x, style.size);
        self.inlines(&mut lines, content, style);
        let center = matches!(
            content,
            [Inline::Math { display: true, .. }] | [Inline::Image(_)]
        );
        if lines.lines.len() <= 3 {
            self.fit(lines.lines.iter().map(Line::height).sum());
        }
        let number = self.next_id();
        let mut active = None;
        for line in lines.lines {
            let h = line.height();
            self.fit(h);
            if active != Some(line.logical) {
                if active.is_some() {
                    self.close();
                }
                self.start_paragraph(number, line.logical, style);
                active = Some(line.logical);
            }
            if quote {
                self.draw(Draw::Rect(x - 10., self.y, 2., h, [157, 144, 232]));
            }
            self.place(
                &line,
                if center {
                    x + (self.page.right - x - line.width) * 0.5
                } else {
                    x
                },
                self.y,
            );
            self.y += h;
        }
        if active.is_some() {
            self.close();
        }
        self.y += 5.;
    }
    pub(super) fn code(&mut self, code: &str, x: f32, language: &str) {
        let size = 9.4 * self.page.scale;
        let mut lines = Lines::new(self.page.right - x - 20., size);
        let snippet = code
            .strip_suffix('\n')
            .unwrap_or(code)
            .replace('\t', "    ");
        let tones = crate::syntax::code::runs(language, &snippet);
        let mut style = Style {
            face: 2,
            size,
            color: [63, 60, 93],
            code: true,
            ..Default::default()
        };
        for (i, line) in snippet.split('\n').enumerate() {
            if i > 0 {
                lines.newline();
            }
            if let Some(row) = tones.get(i) {
                let mut start = 0;
                for &(end, color) in row {
                    style.color = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
                    self.text(&mut lines, &line[start..end], style);
                    start = end;
                }
            } else {
                self.text(&mut lines, line, style);
            }
        }
        self.y += 4.;
        let number = self.next_id();
        let mut active = None;
        for line in lines.lines {
            let h = line.height();
            self.fit(h + 5.);
            if active != Some(line.logical) {
                if active.is_some() {
                    self.close();
                }
                self.start_code(number, line.logical, language);
                active = Some(line.logical);
            }
            self.draw(Draw::Rect(
                x,
                self.y - 3.,
                self.page.right - x,
                h + 6.,
                SOFT,
            ));
            self.place(&line, x + 10., self.y);
            self.y += h;
        }
        if active.is_some() {
            self.close();
        }
        self.y += 11.;
    }
}
