//! Soft wrapping across style runs. A checkpoint records the last permitted
//! break, including a byte offset if neighbouring words share a text run.
//! Moving a suffix preserves text formatting, link targets and inline art.
use super::*;
use unicode_segmentation::UnicodeSegmentation;

const OPEN: &str = "「『（〔［｛【〖〘〚《〈“‘﹁﹃([{￥$£¥€";
const CLOSE: &str = "、。，．？！：；…）〕］｝】〗〙〛》〉”’」』﹂﹄ー〜～％‰℃℉°.,;:!?)]}%";
const GLUE: &str = "\u{00a0}\u{202f}\u{2060}\u{feff}\u{200d}";

fn allowed(last: char, first: char) -> bool {
    if last.is_ascii() && first.is_ascii() {
        return !(matches!(last, '(' | '[' | '{' | '$')
            || matches!(
                first,
                '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '%'
            )
            || last.is_ascii_alphanumeric() && first.is_ascii_alphanumeric());
    }
    !OPEN.contains(last)
        && !CLOSE.contains(first)
        && !GLUE.contains(last)
        && !GLUE.contains(first)
        && !(last == '—' && first == '—')
}

#[derive(Default)]
pub(super) struct Wrapping {
    last: Option<char>,
    point: Option<PointInLine>,
}
struct PointInLine {
    width: f32,
    ascent: f32,
    descent: f32,
    count: usize,
    text_end: usize,
    final_width: f32,
}
impl PointInLine {
    fn new(line: &Line) -> Self {
        let (text_end, final_width) = match line.runs.last() {
            Some(Run {
                item: Item::Text(text, _),
                width,
            }) => (text.len(), *width),
            _ => (0, 0.),
        };
        Self {
            width: line.width,
            ascent: line.ascent,
            descent: line.descent,
            count: line.runs.len(),
            text_end,
            final_width,
        }
    }
    fn split(self, line: &mut Line, other: &mut Line) {
        let trailing = line.runs.split_off(self.count);
        if let Some(Run {
            item: Item::Text(s, style),
            width,
        }) = line.runs.last_mut()
            && s.len() > self.text_end
        {
            other.push_text(&s[self.text_end..], *style, *width - self.final_width);
            s.truncate(self.text_end);
            *width = self.final_width;
        }
        line.width = self.width;
        line.ascent = self.ascent;
        line.descent = self.descent;
        for run in trailing {
            match &run.item {
                Item::Text(_, style) => {
                    other.ascent = other.ascent.max(style.size * 0.86 + style.rise);
                    other.descent = other.descent.max(style.size * 0.26 - style.rise);
                }
                Item::Image(_, h, baseline) => {
                    other.ascent = other.ascent.max(*baseline);
                    other.descent = other.descent.max(h - baseline);
                }
            }
            other.width += run.width;
            other.runs.push(run);
        }
    }
}
impl Lines {
    pub(super) fn reserve(&mut self, w: f32, first: char, last: char, code: bool, reference: bool) {
        let line = self.lines.last_mut().unwrap();
        let can_break =
            code || !reference && self.wrapping.last.is_none_or(|prev| allowed(prev, first));
        if line.width > 0. && line.width + w > self.max + 0.001 {
            let mut other = Line::new(self.base_size);
            other.logical = line.logical;
            if !can_break
                && let Some(point) = self.wrapping.point.take()
                && line.width - point.width + w <= self.max + 0.001
            {
                point.split(line, &mut other);
            }
            self.lines.push(other);
            self.wrapping.point = None;
        } else if can_break && line.width > 0. {
            self.wrapping.point = Some(PointInLine::new(line));
        }
        self.wrapping.last = Some(last);
    }
}

impl Layout<'_> {
    fn token(&self, lines: &mut Lines, word: &str, st: Style, can_split: bool) {
        let Some(first) = word.chars().next() else {
            return;
        };
        if !st.code && word.bytes().all(|c| matches!(c, b' ' | b'\t')) {
            // A soft wrap must not concatenate two English words on
            // re-import. Keep spaces in the text stream at the old baseline,
            // without reserving visible space on the following line.
            let (style, space) = self.glyph(' ', st);
            let w = (space * word.len() as f32).min((lines.max - lines.line().width).max(0.));
            lines.line().push_text(word, style, w);
            lines.wrapping.last = Some(' ');
            return;
        }
        let (style, mut width) = self.glyph(first, st);
        if first.len_utf8() == word.len() {
            lines.reserve(width, first, first, st.code, st.reference);
            lines.line().push_text(word, style, width);
            return;
        }
        let mut last = first;
        let mut uniform = true;
        for c in word[first.len_utf8()..].chars() {
            let (next, w) = self.glyph(c, st);
            uniform &= next == style;
            width += w;
            last = c;
        }
        if can_split && width > lines.max {
            for grapheme in word.graphemes(true) {
                self.token(lines, grapheme, st, false);
            }
            return;
        }
        lines.reserve(width, first, last, st.code, st.reference);
        if uniform {
            lines.line().push_text(word, style, width);
        } else {
            for c in word.chars() {
                let (style, w) = self.glyph(c, st);
                lines.line().push_text(c.encode_utf8(&mut [0; 4]), style, w);
            }
        }
    }
    pub(super) fn text(&self, lines: &mut Lines, s: &str, st: Style) {
        if st.reference {
            self.token(lines, s, st, true);
            return;
        }
        for word in s.split_word_bounds() {
            if word.contains('\n') {
                lines.newline();
            } else {
                self.token(lines, word, st, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn punctuation_does_not_start_a_row_or_leave_a_stranded_opener() {
        let src = "这是一段《科普读物》，来试试看。接着读“写作的目的？”还没有结束……再试试（括号），最后一句！";
        for n in 6..=22 {
            let mut lines = Lines::new(n as f32, 1.);
            for (i, c) in src.chars().enumerate() {
                let st = Style {
                    face: (i / 4) % 2,
                    size: 1.,
                    ..Default::default()
                };
                lines.reserve(1., c, c, false, false);
                lines.line().push_text(&c.to_string(), st, 1.);
            }
            let mut joined = String::new();
            for line in &lines.lines {
                let text = line
                    .runs
                    .iter()
                    .map(|r| match &r.item {
                        Item::Text(s, _) => s.as_str(),
                        _ => unreachable!(),
                    })
                    .collect::<String>();
                assert!(!text.starts_with(|c| CLOSE.contains(c)), "{n}: {text}");
                assert!(!text.ends_with(|c| OPEN.contains(c)), "{n}: {text}");
                assert_eq!(text.chars().count(), line.width as usize);
                assert!(line.width <= n as f32);
                joined.push_str(&text);
            }
            assert_eq!(joined, src);
        }
    }
}
