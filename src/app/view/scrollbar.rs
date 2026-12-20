//! A virtual document has no fixed pixel height. Visible bytes estimate the
//! thumb size, but that estimate must not feed back into a drag in progress.
use super::*;

pub(super) const WIDTH: f32 = 14.;
const MIN_HEIGHT: f32 = 35.;

#[derive(Clone, Copy)]
struct Thumb {
    top: f32,
    height: f32,
    scrollable_bytes: f64,
}

fn track(area: Rect) -> Rect {
    bounds(
        area.right() - WIDTH,
        area.top() + 3.,
        WIDTH,
        area.height() - 6.,
    )
}

impl Thumb {
    fn measure(rows: &[Placed], len: usize, area: Rect) -> Option<Self> {
        let track = track(area);
        if len == 0 || track.height() <= MIN_HEIGHT {
            return None;
        }
        let byte_at = |p: &Placed, y: f32| {
            let f = ((y - p.origin.y) / p.row.height.max(1.)).clamp(0., 1.);
            p.row.start as f64 + (p.row.next - p.row.start) as f64 * f64::from(f)
        };
        let start = byte_at(rows.first()?, area.top());
        let end = byte_at(rows.last()?, area.bottom());
        let visible = (end - start).max(0.);
        let scrollable_bytes = len as f64 - visible;
        if scrollable_bytes <= 0. {
            return None;
        }
        let height = (track.height() * (visible / len as f64) as f32).max(MIN_HEIGHT);
        let progress = (start / scrollable_bytes).clamp(0., 1.) as f32;
        Some(Self {
            top: track.top() + (track.height() - height) * progress,
            height,
            scrollable_bytes,
        })
    }

    fn rect(self, track: Rect) -> Rect {
        bounds(track.left() + 4., self.top, 6., self.height)
    }
}

pub(super) struct Drag {
    thumb: Thumb,
    track: Rect,
    len: usize,
    grab: f32,
}

impl Drag {
    fn start(thumb: Thumb, track: Rect, len: usize, p: Pos2) -> Self {
        let grab = if thumb.rect(track).expand(5.).contains(p) {
            p.y - thumb.top
        } else {
            thumb.height * 0.5
        };
        Self {
            thumb,
            track,
            len,
            grab,
        }
    }

    /// Clamp before comparing so holding the pointer past either end also
    /// leaves the viewport and the other pane's layout cache undisturbed.
    fn move_to(&mut self, y: f32) -> Option<usize> {
        let travel = self.track.height() - self.thumb.height;
        let top = (y - self.grab).clamp(self.track.top(), self.track.top() + travel);
        if top == self.thumb.top || travel <= 0. {
            return None;
        }
        self.thumb.top = top;
        if top >= self.track.top() + travel {
            return Some(self.len);
        }
        let progress = f64::from(top - self.track.top()) / f64::from(travel);
        Some((self.thumb.scrollable_bytes * progress) as usize)
    }
}

impl View {
    /// Use the last painted rows only when picking up the thumb. Subsequent
    /// frames (including the release) use the same track-to-byte mapping.
    pub(super) fn scrollbar_input(&mut self, ui: &Ui, editor: &Editor, frame: &Pane<'_>) -> bool {
        let area = frame.settings.area;
        let len = editor.buf.len();
        let track = track(area);
        if !frame.receives_input() || !frame.focused || len == 0 {
            self.scroll_drag = None;
            return false;
        }
        if frame.pressed
            && ui.rect_contains_pointer(track)
            && let Some(p) = frame.pos
            && let Some(thumb) = Thumb::measure(&self.rows, len, area)
        {
            self.scroll_drag = Some(Drag::start(thumb, track, len, p));
        }
        let Some(drag) = &mut self.scroll_drag else {
            return false;
        };
        if drag.track != track || drag.len != len {
            self.scroll_drag = None;
            return false;
        }
        let target = frame.pos.and_then(|p| drag.move_to(p.y));
        if !frame.down {
            self.scroll_drag = None;
        }
        if let Some(byte) = target {
            self.jump(byte);
            // The outline and status bar were drawn before the editor.
            ui.ctx().request_repaint();
            return true;
        }
        false
    }

    pub(super) fn paint_scrollbar(&self, ui: &Ui, editor: &Editor, cfg: Settings<'_>) {
        let track = track(cfg.area);
        let Some(thumb) = self
            .scroll_drag
            .as_ref()
            .map(|d| d.thumb)
            .or_else(|| Thumb::measure(&self.rows, editor.buf.len(), cfg.area))
        else {
            return;
        };
        let hot = self.scroll_drag.is_some() || cfg.accepting && ui.rect_contains_pointer(track);
        ui.painter().rect_filled(
            thumb.rect(track).expand(if hot { 1. } else { 0. }),
            5,
            if hot {
                cfg.theme.muted
            } else {
                cfg.theme.border
            },
        );
    }
}
