//! Feed synthetic egui events directly to an isolated app. No window,
//! host clipboard, user files, keyboard or mouse are involved.
use super::*;
use crate::app::{Dialog, Rabbit, model::Tab};
use rabbit_markdown::edit::Selection;
mod code_fold;
mod colors;
mod conversion;
mod documents;
mod formatting;
mod images;
mod input;
mod legacy;
mod locale;
mod navigation;
mod panes;
mod performance;
mod queries;
mod remote;
mod restart;
mod resume;
mod review;
mod rich_blocks;
mod scrollbar;
mod settings;
mod updates;
mod width;

const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};
const CTRL_SHIFT: Modifiers = Modifiers {
    shift: true,
    ..CTRL
};

struct Harness {
    app: Rabbit,
    ctx: Context,
    time: f64,
    size: Vec2,
}
impl Harness {
    fn new(s: &str) -> Self {
        let ctx = Context::default();
        let mut app = Rabbit::build(ctx.clone(), false);
        let mut tab = Tab::blank(1);
        tab.edit = Editor::text(s);
        tab.id = 1;
        tab.view.reveal = false;
        tab.view.focused = false;
        app.session.restore(vec![tab], 0);
        let mut h = Self {
            app,
            ctx,
            time: 0.,
            size: vec2(1080., 760.),
        };
        h.idle();
        h.idle();
        h
    }
    fn send(&mut self, modifiers: Modifiers, mut events: Vec<Event>) -> FullOutput {
        events.insert(0, Event::ModifiersChanged(modifiers));
        self.raw_frame(events, true)
    }
    fn raw_frame(&mut self, events: Vec<Event>, focused: bool) -> FullOutput {
        self.time += 0.18;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            max_texture_side: Some(8192),
            time: Some(self.time),
            events,
            focused,
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(input, |ui| self.app.frame(ui));
        output.textures_delta.clear();
        output
    }
    fn event(&mut self, event: Event) -> FullOutput {
        self.send(Modifiers::NONE, vec![event])
    }
    fn idle(&mut self) {
        self.send(Modifiers::NONE, vec![]);
    }
    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let press = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.send(modifiers, vec![press(true)]);
        self.send(Modifiers::NONE, vec![press(false)]);
    }
    fn pointer(&mut self, pos: Pos2, pressed: bool, modifiers: Modifiers) {
        self.send(
            modifiers,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers,
                },
            ],
        );
    }
    fn label_pos(&mut self, text: &str) -> Pos2 {
        self.idle();
        let output = self.send(Modifiers::NONE, vec![]);
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                epaint::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing label {text}"))
    }
    fn click_label(&mut self, text: &str) {
        let pos = self.label_pos(text);
        self.click(pos);
    }
    fn click(&mut self, pos: Pos2) {
        self.pointer(pos, true, Modifiers::NONE);
        self.pointer(pos, false, Modifiers::NONE);
        self.idle();
    }
    fn editor(&self) -> &Editor {
        &self.app.tab().edit
    }
    fn view(&self) -> &View {
        &self.app.tab().view
    }
    fn other(&self) -> &View {
        &self.app.tab().split.as_ref().unwrap().other
    }
    fn wheel(&mut self, position: Pos2, delta: f32, modifiers: Modifiers) {
        self.send(
            modifiers,
            vec![
                Event::PointerMoved(position),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0., delta),
                    phase: TouchPhase::Move,
                    source: MouseWheelSource::Unknown,
                    modifiers,
                },
            ],
        );
    }
    fn text(&self) -> String {
        self.editor().buf.full_text().unwrap()
    }
    fn target(&self, check: impl Fn(&Action) -> bool) -> Pos2 {
        self.view()
            .rows
            .iter()
            .find_map(|r| {
                r.row
                    .targets
                    .iter()
                    .find(|a| check(&a.action))
                    .map(|t| r.origin + t.rect.center().to_vec2())
            })
            .expect("rendered clickable target")
    }
    fn pos(&self, at: usize) -> Pos2 {
        self.view().caret(at).expect("visible caret").center()
    }

    fn drain(&mut self) {
        let start = std::time::Instant::now();
        while !self.app.jobs.is_idle() {
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::yield_now();
            self.idle();
        }
    }

    fn until(&mut self, ready: impl Fn(&Self) -> bool) {
        let timer = std::time::Instant::now();
        while !ready(self) {
            assert!(
                timer.elapsed() < Duration::from_secs(5),
                "timed out waiting for background UI work"
            );
            std::thread::yield_now();
            self.idle();
        }
    }
}

/// Model a deliberately slow drive without relying on thread timing. The
/// preview, keystrokes and final message all go through the normal UI queue.
fn delayed_open(h: &mut Harness, path: &std::path::Path) -> crate::app::jobs::Completion {
    use crate::app::{
        files::Loading,
        jobs::{Completion, Message},
        model::Reading,
    };
    use rabbit_markdown::{
        buffer::Buffer,
        storage::{self, Encoding},
    };
    let contents = "正文\r\n尚未读取的部分 🐇\r\n尾声";
    let prefix = "正文\r\n";
    storage::save(path, &Buffer::new(contents), Encoding::Utf16Be, None).unwrap();
    let mut doc = storage::open(path).unwrap();
    doc.buffer = Buffer::new(prefix);
    let mut tab = Tab::from_opened(path, doc);
    tab.reading = Some(std::sync::Arc::new(Reading::default()));
    h.app.loading.push(Loading {
        path: path.to_path_buf(),
        route: None,
        preview: None,
        pdf: None,
    });
    h.app.jobs.simulate_file_start();
    h.app
        .jobs
        .sender()
        .send(Message::Preview(path.to_path_buf(), Box::new(tab)))
        .unwrap();
    h.idle();
    assert!(h.app.tab().reading.is_some());
    assert_eq!(h.app.jobs.pending(), 1);
    assert_eq!(h.text(), prefix);
    let (tab, notes) = Tab::open(path).unwrap();
    Completion::Opened(path.to_path_buf(), Ok((Box::new(tab), notes)))
}
