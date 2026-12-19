//! Text input, clipboard events, shortcuts and IME composition on the
//! active side of a document. Both pane modes use the same Editor.
use super::*;
impl View {
    pub fn copy(editor: &mut Editor, ctx: &Context, cut: bool) -> Option<Signal> {
        let mut r = editor.sel.range();
        if r.is_empty() {
            let line = editor.current();
            r = line.start..line.next;
        }
        if r.is_empty() {
            return None;
        }
        if r.len() > 64 * 1024 * 1024 {
            return Some(Signal::Notice(
                "选择超过 64 MiB，请分段复制或使用另存为。".into(),
            ));
        }
        ctx.copy_text(if editor.sel.empty() {
            editor.buf.text(r.clone())
        } else {
            editor.selected_markdown(false)
        });
        if cut {
            if editor.sel.empty() {
                editor.replace(r, "");
            } else {
                editor.delete(false, false);
            }
        }
        None
    }
    pub fn input(
        &mut self,
        ctx: &Context,
        editor: &mut Editor,
        events: &[Event],
        auto_pairs: bool,
        slash: bool,
        math_help: bool,
    ) -> Vec<Signal> {
        let mut signals = vec![];
        if !self.focused {
            return signals;
        }
        for event in events {
            let sel = editor.sel;
            let rev = editor.revision;
            if let Some(picker) = &mut self.quick
                && self.ime.is_empty()
                && let Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
            {
                match key {
                    Key::Tab if picker.is_math() && !modifiers.command && !modifiers.alt => {
                        self.quick.take().unwrap().insert(editor);
                        self.caret_changed();
                        continue;
                    }
                    Key::ArrowUp | Key::ArrowDown | Key::Tab
                        if !modifiers.command && !modifiers.alt =>
                    {
                        picker.step(*key == Key::ArrowUp || *key == Key::Tab && modifiers.shift);
                        ctx.request_repaint();
                        continue;
                    }
                    Key::Enter if !modifiers.command && !modifiers.shift && !modifiers.alt => {
                        self.quick.take().unwrap().insert(editor);
                        self.caret_changed();
                        continue;
                    }
                    Key::Escape => {
                        self.quick = None;
                        continue;
                    }
                    Key::Backspace => {}
                    _ if modifiers.command
                        || matches!(
                            key,
                            Key::ArrowLeft
                                | Key::ArrowRight
                                | Key::Home
                                | Key::End
                                | Key::Enter
                                | Key::PageUp
                                | Key::PageDown
                                | Key::Delete
                        ) =>
                    {
                        self.quick = None;
                    }
                    _ => {}
                }
            }
            match event {
                Event::Copy => {
                    signals.extend(Self::copy(editor, ctx, false));
                }
                Event::Cut => {
                    signals.extend(Self::copy(editor, ctx, true));
                }
                Event::Paste(text) => {
                    let smart = !self.source && !ctx.input(|i| i.modifiers.shift);
                    if smart && text.contains('\t') {
                        match editor.paste_table(text) {
                            Ok(true) => {
                                signals
                                    .push(Signal::Notice("已填入单元格，Ctrl + Z 可撤销".into()));
                                self.caret_changed();
                                continue;
                            }
                            Err(e) => {
                                signals.push(Signal::Notice(e.into()));
                                continue;
                            }
                            Ok(false) => {}
                        }
                    }
                    if smart && editor.paste_link(text) {
                        signals.push(Signal::Notice(
                            "已将选中文字设为链接，Ctrl + Z 可撤销".into(),
                        ));
                    } else if smart
                        && editor.sel.empty()
                        && editor.current().text.trim().is_empty()
                        && editor.syntax.block(editor.sel.head).is_none()
                        && let Some(table) = rabbit_markdown::edit::table::spreadsheet(text)
                    {
                        editor.paste(&table);
                        signals.push(Signal::Notice("已粘贴为表格".into()));
                    } else {
                        editor.paste(text);
                    }
                }
                Event::PasteImage(image) => signals.push(Signal::Picture(image.clone())),
                Event::Text(text)
                    if !text.is_empty()
                        && self.ime.is_empty()
                        && !text.contains(['\n', '\r', '\t']) =>
                {
                    if auto_pairs {
                        editor.smart_type(text);
                    } else {
                        editor.type_text(text);
                    }
                }
                Event::Ime(ImeEvent::Preedit { text, .. }) => {
                    self.ime = text.clone();
                    self.caret_changed();
                }
                Event::Ime(ImeEvent::Commit(text)) => {
                    self.ime.clear();
                    if !text.is_empty() {
                        if auto_pairs {
                            editor.smart_type(text);
                        } else {
                            editor.insert(text);
                        }
                    }
                }
                Event::Ime(ImeEvent::DeleteSurrounding {
                    before_chars,
                    after_chars,
                }) => {
                    for _ in 0..(*before_chars).min(4096) {
                        editor.delete(false, false);
                    }
                    for _ in 0..(*after_chars).min(4096) {
                        editor.delete(true, false);
                    }
                }
                Event::WindowFocused(false) => {
                    self.ime.clear();
                    self.dragging = false;
                }
                Event::Key {
                    key,
                    pressed: true,
                    modifiers: m,
                    ..
                } if self.ime.is_empty() => {
                    let cmd = m.command;
                    let shift = m.shift;
                    match *key {
                        Key::Z if cmd && !shift => editor.undo(),
                        Key::Y if cmd => editor.redo(),
                        Key::Z if cmd && shift => editor.redo(),
                        Key::A if cmd => {
                            editor.select_all();
                            self.blink = -1.;
                            continue;
                        }
                        Key::B if cmd => editor.format(Format::Bold),
                        Key::I if cmd => editor.format(Format::Italic),
                        Key::U if cmd => editor.format(Format::Underline),
                        Key::K if cmd => {
                            editor.format(if shift { Format::Image } else { Format::Link })
                        }
                        Key::D if cmd && shift => editor.format(Format::Strike),
                        Key::E if cmd => editor.format(Format::InlineCode),
                        Key::M if cmd => editor.format(if shift {
                            Format::Math
                        } else {
                            Format::InlineMath
                        }),
                        Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 | Key::Num5 | Key::Num6
                            if cmd =>
                        {
                            let n = match key {
                                Key::Num1 => 1,
                                Key::Num2 => 2,
                                Key::Num3 => 3,
                                Key::Num4 => 4,
                                Key::Num5 => 5,
                                _ => 6,
                            };
                            editor.format(Format::Heading(n));
                        }
                        Key::ArrowLeft | Key::ArrowRight if !m.alt => {
                            editor.horizontal(*key == Key::ArrowRight, cmd, shift)
                        }
                        Key::ArrowUp | Key::ArrowDown => {
                            self.vertical(editor, *key == Key::ArrowDown, shift);
                            continue;
                        }
                        Key::Home | Key::End => {
                            self.home_end(editor, *key == Key::End, cmd, shift);
                            continue;
                        }
                        Key::PageUp | Key::PageDown => {
                            self.page(*key == Key::PageDown, shift);
                            continue;
                        }
                        Key::Backspace | Key::Delete => editor.delete(*key == Key::Delete, cmd),
                        Key::Enter if cmd && shift => editor.format(Format::PageBreak),
                        Key::Enter if cmd && !self.source => {
                            if let Some(b) = editor.syntax.block(editor.sel.head) {
                                let end = b.next;
                                if end == editor.buf.len()
                                    && editor.buf.byte(end.saturating_sub(1)) != Some(b'\n')
                                {
                                    editor.replace(end..end, editor.newline);
                                } else {
                                    editor.mov(end, false);
                                }
                                self.reveal = false;
                                self.ensure = true;
                                continue;
                            } else {
                                editor.enter(false);
                            }
                        }
                        Key::Enter if !self.source && editor.in_table() => {
                            if let Err(e) = editor.table_action(if shift {
                                TableAction::Above
                            } else {
                                TableAction::Below
                            }) {
                                signals.push(Signal::Notice(e.into()));
                            }
                        }
                        Key::Enter if self.source && !shift && editor.enter_code() => {}
                        Key::Enter => editor.enter(shift || self.source),
                        Key::Tab if editor.math_step(shift) => {}
                        Key::Tab => {
                            if self.source
                                || !editor.table_next(shift) && (shift || !editor.indent_list())
                            {
                                editor.indent(shift);
                            }
                        }
                        Key::Escape => {
                            editor.dismiss_math_fields();
                            if !editor.sel.empty() {
                                editor.mov(editor.sel.head, false);
                            }
                            self.reveal = false;
                            self.focused = false;
                            self.invalidate();
                            continue;
                        }
                        Key::Equals | Key::Plus if cmd => signals.push(Signal::Zoom(1)),
                        Key::Minus if cmd => signals.push(Signal::Zoom(-1)),
                        Key::Num0 if cmd => signals.push(Signal::Zoom(0)),
                        _ => {}
                    }
                }
                _ => {}
            }
            if editor.sel != sel || editor.revision != rev {
                let math_trigger = match event {
                    Event::Text(s) | Event::Ime(ImeEvent::Commit(s)) => {
                        s.contains('\\') || self.quick.as_ref().is_some_and(quick::Quick::is_math)
                    }
                    Event::Key {
                        key: Key::Backspace,
                        pressed: true,
                        ..
                    } => self.quick.as_ref().is_some_and(quick::Quick::is_math),
                    _ => false,
                };
                if math_help && math_trigger {
                    self.quick = quick::Quick::formula(editor);
                } else if let Some(mut quick) = self.quick.take() {
                    if quick.sync(editor) && !matches!(event, Event::Paste(_) | Event::Cut) {
                        self.quick = Some(quick);
                    }
                } else if slash
                    && !self.source
                    && sel.empty()
                    && matches!(event,Event::Text(s)|Event::Ime(ImeEvent::Commit(s)) if s=="/")
                {
                    self.quick = quick::Quick::start(editor);
                }
                self.caret_changed();
            }
        }
        signals
    }
}
