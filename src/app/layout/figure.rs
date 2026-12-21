//! A diagram, equation or picture is one hit-testable row with an editable source span.
use super::*;
impl Engine<'_> {
    pub(super) fn art_key(&self, b: &syntax::Block) -> ArtKey {
        let source = self.edit.buf.text(b.body.clone());
        match b.kind {
            BlockKind::Mermaid => ArtKey::Diagram(source, self.theme.dark),
            BlockKind::OpenUi => ArtKey::OpenUi(source, self.theme.dark),
            _ => ArtKey::Math(source, true, self.theme.dark),
        }
    }
    pub(super) fn figure(&mut self, row: &mut Row, b: &syntax::Block) {
        self.picture(row, self.art_key(b), Some(b.body.start), "");
        row.next = b.next;
        row.last = b.next == self.edit.buf.len()
            && self.edit.buf.byte(b.next.saturating_sub(1)) != Some(b'\n');
        row.end = if row.last {
            b.next
        } else {
            b.next.saturating_sub(1)
        };
    }
    pub(super) fn picture(
        &mut self,
        row: &mut Row,
        key: ArtKey,
        edit_at: Option<usize>,
        alt: &str,
    ) {
        let z = self.zoom;
        let t = self.theme;
        let start = row.height;
        let status = self.media.get(key.clone());
        if let ArtKey::Remote(url) = &key
            && !matches!(status, Status::Ready(_))
        {
            let site = crate::app::remote::host(url);
            let (label, button, detail, color) = match status {
                Status::Blocked => (
                    tr!("远程图片已暂停"),
                    tr!("查看选项"),
                    tr!("自动加载已关闭，可单独加载这张图片。").to_string(),
                    t.minor,
                ),
                Status::Error(error) => (
                    tr!("远程图片未能加载"),
                    tr!("查看原因"),
                    error.to_string(),
                    t.error,
                ),
                _ => (
                    tr!("正在加载图片…"),
                    tr!("查看"),
                    tr!("仅在图片进入视野时开始下载。").to_string(),
                    t.minor,
                ),
            };
            let alt: String = alt.trim().chars().take(60).collect();
            let caption = if alt.is_empty() {
                format!("{label}  ·  {site}")
            } else {
                format!("{alt}  ·  {label}  ·  {site}")
            };
            let h = 46. * z;
            let y = start + h * 0.5;
            row.height += h;
            row.background(bounds(0., start + 2., self.width, h - 4.), 7, t.code_bg);
            let required = text_width(self.p, button, bold(13. * z)) + 17. * z;
            let btn = (self.width - 10. * z).max(1.).min(required.max(86. * z));
            if self.width > btn + 64. * z {
                row.paint
                    .push(Paint::Icon(pos2(19. * z, y), ph::IMAGE, 18. * z, t.muted));
                row.paint.push(Paint::Short(
                    pos2(37. * z, y),
                    caption,
                    font(13. * z),
                    color,
                    (self.width - btn - 56. * z).max(4.),
                ));
            }
            let rect = bounds(self.width - btn - 5. * z, start + 7. * z, btn, h - 14. * z);
            row.paint.push(Paint::Fill(rect, 6, t.selected));
            row.paint.push(Paint::Label(
                rect.center(),
                Align2::CENTER_CENTER,
                if btn < required { "…" } else { button }.into(),
                bold(13. * z),
                t.accent,
            ));
            let key = Arc::new(key);
            row.target(rect, Action::Enlarge(key.clone(), edit_at), detail.clone());
            if let Some(at) = edit_at {
                row.target(
                    bounds(0., start, self.width, h),
                    Action::Media(at, key),
                    msg!("{0}\n点击编辑源码，Ctrl + 点击查看选项", detail),
                );
            }
            return;
        }
        let (width, tip) = match status {
            Status::Ready(tex) => {
                let max_h = if matches!(key, ArtKey::OpenUi(..)) {
                    960. * z
                } else {
                    540. * z
                };
                let size = tex.fit(z, vec2(self.width, max_h));
                let rect =
                    Rect::from_min_size(pos2((self.width - size.x) * 0.5, start + 6. * z), size);
                row.paint.push(Paint::Image(rect, tex));
                row.height += size.y + 12. * z;
                (
                    size.x + 16.,
                    if edit_at.is_some() {
                        tr!("点击编辑源码，Ctrl + 点击放大查看")
                    } else {
                        tr!("点击放大预览")
                    }
                    .into(),
                )
            }
            Status::Waiting | Status::Blocked => {
                row.height += 50. * z;
                row.paint.push(Paint::Label(
                    pos2(self.width * 0.5, start + 25. * z),
                    Align2::CENTER_CENTER,
                    tr!("正在排版…").into(),
                    font(13. * z),
                    t.muted,
                ));
                (self.width, tr!("正在排版…").into())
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
                Action::Enlarge(Arc::new(key), None)
            },
            tip,
        );
    }
}
