//! A diagram, equation or picture is one hit-testable row with an editable source span.
use super::*;
impl Engine<'_> {
    pub(super) fn art_key(&self, b: &syntax::Block) -> ArtKey {
        let source = self.edit.buf.text(b.body.clone());
        if matches!(b.kind, BlockKind::Mermaid) {
            ArtKey::Diagram(source, self.theme.dark)
        } else {
            ArtKey::Math(source, true, self.theme.dark)
        }
    }
    pub(super) fn figure(&mut self, row: &mut Row, b: &syntax::Block) {
        self.picture(row, self.art_key(b), Some(b.body.start));
        row.next = b.next;
        row.last = b.next == self.edit.buf.len()
            && self.edit.buf.byte(b.next.saturating_sub(1)) != Some(b'\n');
        row.end = if row.last {
            b.next
        } else {
            b.next.saturating_sub(1)
        };
    }
    pub(super) fn picture(&mut self, row: &mut Row, key: ArtKey, edit_at: Option<usize>) {
        let z = self.zoom;
        let t = self.theme;
        let start = row.height;
        let (width, tip) = match self.media.get(key.clone()) {
            Status::Ready(tex) => {
                let size = tex.fit(z, vec2(self.width, 540. * z));
                let rect =
                    Rect::from_min_size(pos2((self.width - size.x) * 0.5, start + 6. * z), size);
                row.paint.push(Paint::Image(rect, tex));
                row.height += size.y + 12. * z;
                (
                    size.x + 16.,
                    if edit_at.is_some() {
                        "点击编辑源码，Ctrl + 点击放大查看"
                    } else {
                        "点击放大预览"
                    }
                    .into(),
                )
            }
            Status::Waiting => {
                row.height += 50. * z;
                row.paint.push(Paint::Label(
                    pos2(self.width * 0.5, start + 25. * z),
                    Align2::CENTER_CENTER,
                    "正在排版…".into(),
                    font(13. * z),
                    t.muted,
                ));
                (self.width, "正在排版…".into())
            }
            Status::Error(e) => {
                if edit_at.is_none()
                    && matches!(key, ArtKey::Math(..))
                    && self.edit.math_completion().is_some()
                {
                    return;
                }
                row.height += 42. * z;
                row.background(
                    bounds(0., start + 2., self.width, 42. * z - 4.),
                    6,
                    t.code_bg,
                );
                row.paint.push(Paint::Icon(
                    pos2(18. * z, start + 21. * z),
                    ph::WARNING_CIRCLE,
                    17. * z,
                    t.error,
                ));
                let short = e
                    .chars()
                    .take(((self.width - 52. * z) / (13. * z)).max(1.) as usize)
                    .collect::<String>();
                row.label(35. * z, start + 21. * z, short, font(13. * z), t.error);
                (self.width, e.to_string())
            }
        };
        row.target(
            bounds((self.width - width) * 0.5, start, width, row.height - start),
            if let Some(at) = edit_at {
                Action::Media(at, Arc::new(key))
            } else {
                Action::Enlarge(Arc::new(key))
            },
            tip,
        );
    }
}
