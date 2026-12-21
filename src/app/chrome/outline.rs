//! Dragging the outline does not change the document until the pointer
//! is released over an unambiguous heading in the same revision.
use super::*;

pub(super) fn drag(
    ui: &Ui,
    t: Palette,
    tab: &mut model::Tab,
    area: Rect,
    height: f32,
    max: f32,
) -> Option<Cmd> {
    let (from, revision) = tab.outline_drag?;
    let (pos, down, released) = ui.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
        )
    });
    if !down || revision != tab.edit.revision {
        tab.outline_drag = None;
    }
    if (!down && !released) || revision != tab.edit.revision {
        return None;
    }
    let p = pos?;
    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    if !area.contains(p) {
        return None;
    }
    if down {
        let top = (area.top() + 26. - p.y).max(0.);
        let bottom = (p.y - area.bottom() + 26.).max(0.);
        if top != bottom {
            let dt = ui.input(|i| i.stable_dt.min(0.04));
            let next = (tab.outline_scroll + (bottom - top) * dt * 26.).clamp(0., max);
            if next != tab.outline_scroll {
                tab.outline_scroll = next;
                ui.ctx().request_repaint();
            }
        }
    }
    let edit = &tab.edit;
    let heads = &edit.syntax.headings;
    let index = heads.binary_search_by_key(&from, |h| h.at).ok()?;
    let level = heads[index].level;
    let y = (p.y - area.top() + tab.outline_scroll) / height;
    let hovered = (y as usize).min(heads.len() - 1);
    let mut dest = hovered;
    while dest > 0 && heads[dest].level > level {
        dest -= 1;
    }
    if dest == index {
        return None;
    }
    let to = heads[dest].at;
    // Crossing a sibling defaults to swapping places, also when its label
    // is hit in the middle. Drop on an indented descendant to follow it.
    let after = dest != hovered || (y - dest as f32) >= if dest > index { 0.36 } else { 0.64 };
    let valid = edit.can_move_section(from, to, after);
    if released {
        return valid.ok().map(|_| Cmd::DropChapter(from, to, after));
    }
    let painter = ui.painter().with_clip_rect(area);
    let top = area.top() - tab.outline_scroll;
    let row = bounds(
        area.left(),
        top + dest as f32 * height,
        area.width(),
        height - 1.,
    );
    let color = if valid.is_ok() { t.accent } else { t.muted };
    let message = if let Err(error) = valid {
        error.into()
    } else {
        let edge = if after {
            let end = edit.section(to)?.end;
            top + heads.partition_point(|h| h.at < end) as f32 * height
        } else {
            row.top()
        };
        let y = edge.clamp(area.top() + 1., area.bottom() - 1.);
        painter.hline(area.x_range(), y, Stroke::new(2., t.accent));
        painter.circle_filled(pos2(area.left() + 3., y), 3., t.accent);
        let label = heads[dest].label().chars().take(26).collect::<String>();
        msg!(
            "移动到「{0}」{1}",
            label,
            if after { tr!("之后") } else { tr!("之前") }
        )
    };
    let painter = ui.ctx().layer_painter(LayerId::new(
        Order::Tooltip,
        ui.scope_id().with("outline-drag"),
    ));
    let w = 310f32.min(ui.max_rect().width() - 16.);
    let box_rect = bounds(
        (p.x + 15.).min(ui.max_rect().right() - w - 8.),
        (p.y + 13.).min(ui.max_rect().bottom() - 48.),
        w,
        37.,
    );
    painter.rect_filled(
        box_rect.translate(vec2(0., 2.)).expand(2.),
        9,
        Color32::from_black_alpha(13),
    );
    painter.rect_filled(box_rect, 8, t.panel);
    stroke(&painter, box_rect, 8, t.border);
    short(
        &painter,
        box_rect.left_center() + vec2(12., 0.),
        &message,
        bold(13.),
        color,
        w - 24.,
    );
    None
}
