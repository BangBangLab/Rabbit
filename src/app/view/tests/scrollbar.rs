use super::*;

// A thumb at its minimum size can cover very different numbers of bytes on
// either side of this boundary, although the visible line count barely changes.
fn mixed_document() -> String {
    let short = "x\n".repeat(8000);
    let dense = "A long line of text in the middle of a much sparser document.\n";
    format!("{short}{}{short}", dense.repeat(80))
}

fn thumb(h: &mut Harness) -> Rect {
    let x = h.size.x - 7.;
    h.send(Modifiers::NONE, vec![])
        .shapes
        .into_iter()
        .find_map(|s| match s.shape {
            Shape::Rect(r)
                if (r.rect.center().x - x).abs() < 0.1
                    && (5.9..=8.1).contains(&r.rect.width())
                    && r.rect.height() >= 34.9 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("right scrollbar")
}

fn position(v: &View) -> (usize, f32) {
    let first = &v.rows[0];
    (first.row.start, first.origin.y)
}

#[test]
fn holding_after_a_fast_drag_keeps_the_same_visible_rows() {
    let text = mixed_document();
    let mut h = Harness::new(&text);
    h.until(|h| h.app.tab().pending_index.is_none());
    let handle = thumb(&mut h);
    let travel = h.view().key.unwrap().rect.height() - 6. - handle.height();
    let stop = (text.find("A long").unwrap() + 160) as f32 / text.len() as f32;
    let start = handle.center();
    let end = start + vec2(0., travel * stop);
    h.pointer(start, true, Modifiers::NONE);
    assert!(h.view().scroll_drag.is_some());
    h.event(Event::PointerMoved(end));
    let stopped = position(h.view());
    assert!(stopped.0 >= text.find("A long").unwrap());
    // The indexer or egui may wake the whole app once. Check that the UI
    // can actually go idle with the button down, and that every wakeup
    // leaves the visible rows untouched.
    let mut can_idle = false;
    for frame in 0..64 {
        if frame == 16 {
            h.ctx.request_repaint();
        }
        let output = h.raw_frame(vec![], true);
        assert_eq!(position(h.view()), stopped);
        assert!(h.view().key.is_some());
        can_idle |= frame > 16
            && !output.viewport_output[&ViewportId::ROOT]
                .repaint_delay
                .is_zero();
    }
    assert!(can_idle, "holding the thumb kept the repaint loop running");
    // Repeated events at the same height and sideways motion must do nothing.
    for dx in [0., -70., -210., 0.] {
        h.event(Event::PointerMoved(end + vec2(dx, 0.)));
        assert_eq!(position(h.view()), stopped);
    }
    let held = thumb(&mut h);
    assert!((held.center().y - end.y).abs() < 0.01);
    h.event(Event::PointerMoved(end + vec2(0., 140.)));
    assert!(position(h.view()).0 > stopped.0);
    h.event(Event::PointerMoved(end));
    assert_eq!(position(h.view()), stopped);
    h.pointer(end, false, Modifiers::NONE);
    assert!(h.view().scroll_drag.is_none());
    h.idle();
    assert_eq!(position(h.view()), stopped);
    assert_eq!(h.editor().revision, 0);
    assert_eq!(h.editor().sel.head, 0);
}

#[test]
fn pressing_a_large_thumb_preserves_partial_rows_and_clamps_at_both_ends() {
    for source in [false, true] {
        let mut h = Harness::new(&"一段中文 / English 🐇\n".repeat(80));
        if source {
            h.key(Key::Slash, CTRL);
        }
        h.app.tab_mut().view.scroll_by(117.5);
        h.idle();
        let handle = thumb(&mut h);
        assert!(handle.height() > 50.);
        let start = handle.center_bottom() - vec2(0., 4.);
        let initial = position(h.view());
        h.pointer(start, true, Modifiers::NONE);
        h.idle();
        assert_eq!(position(h.view()), initial);
        assert!(h.view().scroll_drag.is_some());
        let bottom = start + vec2(-80., h.size.y);
        h.event(Event::PointerMoved(bottom));
        let last = position(h.view());
        assert!(h.view().rows.last().unwrap().row.last);
        h.event(Event::PointerMoved(bottom + vec2(0., 200.)));
        assert_eq!(position(h.view()), last);
        let above = pos2(start.x - 60., -12.);
        h.event(Event::PointerMoved(above));
        assert_eq!((h.view().anchor, h.view().offset), (0, 0.));
        // A final move and button-up can arrive in one frame.
        let release = start + vec2(0., 120.);
        h.pointer(release, false, Modifiers::NONE);
        assert!(!h.view().dragging && h.view().scroll_drag.is_none());
        let released = position(h.view());
        assert!(released.0 > initial.0 && released.0 < last.0);
        h.event(Event::PointerMoved(above));
        assert_eq!(position(h.view()), released);
        h.wheel(h.size.to_pos2() * 0.6, -60., Modifiers::NONE);
        assert_ne!(position(h.view()), released);
    }
}

#[test]
fn track_click_and_drag_keep_hidpi_split_panes_in_sync_without_oscillation() {
    let mut h = Harness::new(&mixed_document());
    h.size = vec2(2560., 1390.);
    h.ctx.set_pixels_per_point(1.5);
    h.key(Key::Slash, CTRL);
    h.key(Key::Slash, CTRL_SHIFT);
    assert!(h.view().source && !h.other().source);
    let bar = thumb(&mut h);
    let press = pos2(bar.center().x, 420.);
    h.pointer(press, true, Modifiers::NONE);
    assert!(!h.view().source && h.other().source);
    assert!(h.view().anchor > 0);
    assert!((thumb(&mut h).center().y - press.y).abs() < 0.1);
    for y in [1070., 625., 630., 350., 1070.] {
        h.event(Event::PointerMoved(pos2(press.x, y)));
        let current = (position(h.view()), position(h.other()));
        let shared = h.view().rows[h.view().rows.len() / 3].row.start;
        assert!(h.other().rows.iter().any(|r| r.row.has(shared)));
        for _ in 0..12 {
            h.idle();
            assert_eq!((position(h.view()), position(h.other())), current);
        }
    }
    h.pointer(pos2(press.x, 1070.), false, Modifiers::NONE);
    assert!(h.view().scroll_drag.is_none() && h.other().scroll_drag.is_none());
    assert!(h.editor().sel.empty());
}

#[test]
fn losing_the_window_or_replacing_the_document_drops_thumb_capture() {
    let mut h = Harness::new(&"普通正文\n".repeat(450));
    let start = thumb(&mut h).center();
    h.pointer(start, true, Modifiers::NONE);
    assert!(h.view().scroll_drag.is_some());
    h.raw_frame(vec![], false);
    assert!(h.view().scroll_drag.is_none());
    h.pointer(start, false, Modifiers::NONE);
    h.pointer(start, true, Modifiers::NONE);
    assert!(h.view().scroll_drag.is_some());
    h.app.tab_mut().edit = Editor::text("");
    h.app.tab_mut().view.invalidate();
    h.pointer(start + vec2(0., 300.), false, Modifiers::NONE);
    assert!(h.view().scroll_drag.is_none());
    assert_eq!(h.view().anchor, 0);
}

#[test]
fn a_coalesced_press_and_move_uses_the_original_grip() {
    let mut h = Harness::new(&"从这里开始。\n".repeat(110));
    let handle = thumb(&mut h);
    let start = handle.center_top() + vec2(0., 7.);
    let delta = vec2(-25., 287.);
    h.send(
        Modifiers::NONE,
        vec![button(start, true), Event::PointerMoved(start + delta)],
    );
    assert!(h.view().scroll_drag.is_some() && !h.view().dragging);
    let moved = thumb(&mut h);
    assert!((moved.center().y - handle.center().y - delta.y).abs() < 0.1);
    h.pointer(start + delta, false, Modifiers::NONE);
    assert_eq!(h.editor().sel.head, 0);
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn a_fast_cross_pane_drag_belongs_to_the_pane_where_it_started() {
    for start_in_source in [false, true] {
        let mut h = Harness::new(&mixed_document());
        if start_in_source {
            h.key(Key::Slash, CTRL);
        }
        h.key(Key::Slash, CTRL_SHIFT);
        assert_eq!(h.view().source, start_in_source);
        let grip = thumb(&mut h).center();
        let across = pos2(260., grip.y + 255.);
        h.send(
            Modifiers::NONE,
            vec![button(grip, true), Event::PointerMoved(across)],
        );
        assert!(!h.view().source && h.view().scroll_drag.is_some());
        assert!(h.other().scroll_drag.is_none());
        assert!(h.view().anchor > 0 && h.other().anchor > 0);
        let stopped = (position(h.view()), position(h.other()));
        for _ in 0..12 {
            h.idle();
            assert_eq!((position(h.view()), position(h.other())), stopped);
        }
        h.pointer(across, false, Modifiers::NONE);
        assert_eq!(h.editor().sel.head, 0);
        assert!(!h.view().dragging && !h.other().dragging);
    }
}

#[test]
fn a_complete_drag_in_one_frame_never_clicks_the_text() {
    for dy in [0., 255.] {
        let mut h = Harness::new(&"some text\n".repeat(4000));
        let grip = thumb(&mut h).center();
        let end = grip + vec2(-250., dy);
        h.send(
            Modifiers::NONE,
            vec![
                button(grip, true),
                Event::PointerMoved(end),
                button(end, false),
                Event::PointerMoved(end + vec2(10., 120.)),
            ],
        );
        assert_eq!(h.editor().sel.head, 0);
        assert!(!h.view().dragging && h.view().scroll_drag.is_none());
        assert_eq!(h.view().anchor > 0, dy > 0.);
        let released = position(h.view());
        h.idle();
        assert_eq!(position(h.view()), released);
        assert!((thumb(&mut h).center().y - end.y).abs() < 0.2);
    }
}

#[test]
fn dragging_within_one_screen_spanning_paragraph_reaches_the_last_line() {
    let text = "a fairly long paragraph with no explicit line breaks. ".repeat(72);
    for source in [false, true] {
        let mut h = Harness::new(&text);
        h.size = vec2(680., 430.);
        if source {
            h.key(Key::Slash, CTRL);
        }
        h.idle();
        let start = thumb(&mut h).center();
        let first_y = position(h.view()).1;
        h.pointer(start, true, Modifiers::NONE);
        h.event(Event::PointerMoved(start + vec2(0., 93.)));
        let middle = position(h.view());
        assert!(middle.1 < first_y - 30., "wrapped row stayed at {middle:?}");
        h.idle();
        assert_eq!(position(h.view()), middle);
        let end = start + vec2(0., 600.);
        h.event(Event::PointerMoved(end));
        let last = h.pos(text.len());
        assert!(last.y < h.size.y && last.y > h.size.y / 2.);
        h.pointer(end, false, Modifiers::NONE);
        assert_eq!(h.pos(text.len()), last);
    }
}
