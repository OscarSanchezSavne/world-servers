//! SSH shell console: all network work is confined to a worker thread.
use std::{collections::VecDeque, io::{Read, Write}, sync::{mpsc, Mutex}, time::Duration};
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use crate::{core::{server::manager::Server, system::setup}, ui::utilities::{ExecutionState, HostKeyPrompt}};

const INITIAL_ROWS: u16 = 24;
const INITIAL_COLS: u16 = 80;

enum Event { Output(Vec<u8>), Status(String), Ready, HostKey(HostKeyPrompt), Closed(String) }
enum Input { Data(Vec<u8>), Resize(u16, u16), Close }

#[derive(Resource, Default)]
pub(crate) struct TerminalModal {
    sessions: Vec<Shell>,
    next_id: u64,
}
struct Shell {
    id: u64,
    server: String,
    tx: mpsc::Sender<Input>,
    rx: Mutex<mpsc::Receiver<Event>>,
    parser: vt100::Parser,
    size: (u16, u16),
    prompt: Option<HostKeyPrompt>,
    focus_id: Option<egui::Id>,
    closed: bool,
    ready: bool,
}
impl Drop for Shell {
    fn drop(&mut self) {
        if let Some(prompt) = self.prompt.take() { let _ = prompt.response.send(false); }
        let _ = self.tx.send(Input::Close);
    }
}
impl TerminalModal {
    pub(crate) fn open(&mut self, server: Server) {
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).expect("SSH terminal ID exhausted");
        let name = format!("{} ({})", server.server_name, server.server_ip);
        let (send_input, read_input) = mpsc::channel();
        let (send_event, read_event) = mpsc::sync_channel(128);
        let prefix = setup::get_config_prefix();
        std::thread::spawn(move || {
            setup::set_config_prefix(prefix);
            let send_error = send_event.clone();
            if let Err(error) = run_shell(server, read_input, send_event) {
                let _ = send_error.send(Event::Closed(error));
            }
        });
        self.sessions.push(Shell { id, server: name, tx: send_input, rx: Mutex::new(read_event), parser: vt100::Parser::new(INITIAL_ROWS.try_into().unwrap(), INITIAL_COLS.try_into().unwrap(), 2000), size: (INITIAL_ROWS, INITIAL_COLS), prompt: None, focus_id: None, closed: false, ready: false });
    }
}

fn run_shell(server: Server, input: mpsc::Receiver<Input>, output: mpsc::SyncSender<Event>) -> Result<(), String> {
    let (events, rx) = mpsc::channel();
    let mut pending = VecDeque::new();
    let mut size = None;
    // Authentication (including unknown host confirmation) runs on a dedicated
    // thread. Forward its messages while waiting, and reject prompts on close.
    let connection = std::thread::spawn(move || server.open_session(Some(&events)));
    let session = loop {
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(ExecutionState::HostKeyUnknown(_, prompt)) => {
                if output.send(Event::HostKey(prompt)).is_err() { return Ok(()); }
            }
            Ok(ExecutionState::Message(_, message)) => { if output.send(Event::Status(message)).is_err() { return Ok(()); } }
            Ok(_) => {},
            Err(mpsc::RecvTimeoutError::Timeout) => {},
            Err(mpsc::RecvTimeoutError::Disconnected) => break connection.join().map_err(|_| "SSH connection worker failed".to_string())??,
        }
        if !collect_input(&input, &mut pending, &mut size) { return Ok(()); }
    };
    let mut channel = session.channel_session().map_err(|e| format!("Cannot open SSH channel: {e}"))?;
    channel.request_pty("xterm", None, Some((80, 24, 0, 0))).map_err(|e| format!("Cannot allocate remote terminal: {e}"))?;
    channel.shell().map_err(|e| format!("Cannot start remote shell: {e}"))?;
    session.set_blocking(false);
    if output.send(Event::Ready).is_err() { return Ok(()); }
    let mut buf = [0; 4096];
    loop {
        if !collect_input(&input, &mut pending, &mut size) { return Ok(()); }
        if let Some((rows, cols)) = size.take() {
            if let Err(error) = channel.request_pty_size(cols as u32, rows as u32, None, None) {
                if error.code() == ssh2::ErrorCode::Session(-37) { size = Some((rows, cols)); }
            }
        }
        if !pending.is_empty() {
            let data = pending.make_contiguous();
            match channel.write(data) {
                Ok(n) => { pending.drain(..n); }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {},
                Err(e) => return Err(format!("SSH write failed: {e}")),
            }
        }
        match channel.read(&mut buf) {
            Ok(n) if n > 0 => if output.send(Event::Output(buf[..n].to_vec())).is_err() { return Ok(()); },
            Ok(_) => {},
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {},
            Err(e) => return Err(format!("SSH read failed: {e}")),
        }
        if channel.eof() { let _ = output.send(Event::Closed("Remote session ended".into())); return Ok(()); }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn collect_input(input: &mpsc::Receiver<Input>, pending: &mut VecDeque<u8>, size: &mut Option<(u16, u16)>) -> bool {
    loop {
        match input.try_recv() {
            Ok(Input::Data(data)) => pending.extend(data),
            Ok(Input::Resize(rows, cols)) => *size = Some((rows, cols)),
            Ok(Input::Close) | Err(mpsc::TryRecvError::Disconnected) => return false,
            Err(mpsc::TryRecvError::Empty) => return true,
        }
    }
}

// Convert keys to terminal sequences rather than editing a local command field.
// This lets the remote shell and interactive programs handle navigation.
fn terminal_key(key: egui::Key, modifiers: egui::Modifiers, application_cursor: bool) -> Option<Vec<u8>> {
    use egui::Key;
    if modifiers.ctrl && !modifiers.alt {
        let byte = match key {
            Key::A => 1, Key::B => 2, Key::C => 3, Key::D => 4, Key::E => 5,
            Key::F => 6, Key::G => 7, Key::H => 8, Key::I => 9, Key::J => 10,
            Key::K => 11, Key::L => 12, Key::M => 13, Key::N => 14, Key::O => 15,
            Key::P => 16, Key::Q => 17, Key::R => 18, Key::S => 19, Key::T => 20,
            Key::U => 21, Key::V => 22, Key::W => 23, Key::X => 24, Key::Y => 25,
            Key::Z => 26, _ => return None,
        };
        return Some(vec![byte]);
    }
    Some(match key {
        Key::Enter => b"\r".to_vec(), Key::Backspace => vec![127], Key::Tab => b"\t".to_vec(),
        Key::Escape => vec![27],
        Key::ArrowUp => if application_cursor { b"\x1bOA" } else { b"\x1b[A" }.to_vec(),
        Key::ArrowDown => if application_cursor { b"\x1bOB" } else { b"\x1b[B" }.to_vec(),
        Key::ArrowRight => if application_cursor { b"\x1bOC" } else { b"\x1b[C" }.to_vec(),
        Key::ArrowLeft => if application_cursor { b"\x1bOD" } else { b"\x1b[D" }.to_vec(),
        Key::Home => b"\x1b[H".to_vec(), Key::End => b"\x1b[F".to_vec(),
        Key::Delete => b"\x1b[3~".to_vec(), Key::Insert => b"\x1b[2~".to_vec(),
        Key::PageUp => b"\x1b[5~".to_vec(), Key::PageDown => b"\x1b[6~".to_vec(),
        Key::F1 => b"\x1bOP".to_vec(), Key::F2 => b"\x1bOQ".to_vec(), Key::F3 => b"\x1bOR".to_vec(), Key::F4 => b"\x1bOS".to_vec(),
        Key::F5 => b"\x1b[15~".to_vec(), Key::F6 => b"\x1b[17~".to_vec(), Key::F7 => b"\x1b[18~".to_vec(), Key::F8 => b"\x1b[19~".to_vec(),
        Key::F9 => b"\x1b[20~".to_vec(), Key::F10 => b"\x1b[21~".to_vec(), Key::F11 => b"\x1b[23~".to_vec(), Key::F12 => b"\x1b[24~".to_vec(),
        _ => return None,
    })
}

fn terminal_paste(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed { format!("\x1b[200~{text}\x1b[201~").into_bytes() } else { text.as_bytes().to_vec() }
}

fn terminal_has_focus(ui: &egui::Ui, response: &egui::Response) -> bool {
    if response.clicked() {
        response.request_focus();
        // Install the filter on the next frame, once egui recognizes the new focus.
        ui.ctx().request_repaint();
    }
    let focused = response.has_focus();
    if focused {
        ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, egui::EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        }));
    }
    focused
}

pub(crate) fn terminal_modal(mut contexts: EguiContexts, mut terminal: ResMut<TerminalModal>, session: Res<crate::visualizer::system::workspace_panel::Session>) {
    if !session.active { terminal.sessions.clear(); return; }
    if terminal.sessions.is_empty() { return; }
    let Ok(ctx) = contexts.ctx_mut() else { return; };
    terminal.sessions.retain_mut(|shell| show_terminal(ctx, shell));
    // Decide after all windows have been drawn: focus can move between two
    // consoles during a frame, and the same key must never reach both.
    let focus = ctx.memory(|memory| memory.focused());
    let events = ctx.input(|input| input.events.clone());
    dispatch_terminal_input(&terminal.sessions, focus, &events);
}

fn show_terminal(ctx: &egui::Context, shell: &mut Shell) -> bool {
    shell.focus_id = None;
    while let Ok(event) = shell.rx.get_mut().unwrap().try_recv() {
        match event {
            Event::Output(bytes) => shell.parser.process(&bytes),
            Event::Status(status) => shell.parser.process(format!("\r\n[{status}]\r\n").as_bytes()),
            Event::Ready => { shell.ready = true; shell.parser.process(b"\r\n[SSH shell connected]\r\n"); },
            Event::HostKey(prompt) => shell.prompt = Some(prompt),
            Event::Closed(message) => { shell.parser.process(format!("\r\n[{message}]\r\n").as_bytes()); shell.closed = true; },
        }
    }
    let mut open = true;
    // Cascade new windows so multiple consoles remain accessible immediately.
    let offset = (shell.id % 8) as f32 * 32.0;
    egui::Window::new(format!("SSH console #{} — {}", shell.id + 1, shell.server))
        .id(egui::Id::new(("ssh_terminal_window", shell.id)))
        .default_pos(egui::pos2(40.0 + offset, 60.0 + offset))
        .open(&mut open).resizable(true).default_size([800.0, 480.0]).min_size([320.0, 180.0])
        .show(ctx, |ui| {
            if let Some(prompt) = shell.prompt.take() {
                ui.group(|ui| {
                    ui.colored_label(egui::Color32::YELLOW, "Unknown SSH host key. Verify this fingerprint through a trusted channel before accepting.");
                    ui.label(format!("{} · {}", prompt.host, prompt.algorithm));
                    ui.monospace(&prompt.fingerprint);
                    ui.horizontal(|ui| {
                        if ui.button("Reject").clicked() { let _ = prompt.response.send(false); }
                        else if ui.button("Accept and connect").clicked() { let _ = prompt.response.send(true); }
                        else { shell.prompt = Some(prompt); }
                    });
                });
            }
            let font = egui::FontId::monospace(14.0);
            let (char_width, row_height) = ui.fonts_mut(|fonts| {
                (fonts.glyph_width(&font, 'M'), fonts.row_height(&font))
            });
            let available = ui.available_size().max(egui::vec2(40.0, 40.0));
            let cols = ((available.x - 16.0) / char_width).floor().clamp(10.0, 400.0) as u16;
            let rows = ((available.y - 16.0) / row_height).floor().clamp(2.0, 200.0) as u16;
            if shell.size != (rows, cols) {
                shell.size = (rows, cols);
                shell.parser.set_size(rows.try_into().unwrap(), cols.try_into().unwrap());
                let _ = shell.tx.send(Input::Resize(rows, cols));
            }
            let (rect, response) = ui.allocate_exact_size(available, egui::Sense::click());
            shell.focus_id = Some(response.id);
            let focused = terminal_has_focus(ui, &response);
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(rect, 3.0, egui::Color32::from_rgb(3, 10, 18));
            let origin = rect.min + egui::vec2(8.0, 8.0);
            painter.text(origin, egui::Align2::LEFT_TOP, shell.parser.screen().contents(), font, egui::Color32::LIGHT_GRAY);
            if focused && shell.ready && !shell.closed && shell.prompt.is_none() {
                let (row, col) = shell.parser.screen().cursor_position();
                let cursor = origin + egui::vec2(col as f32 * char_width, row as f32 * row_height);
                if !shell.parser.screen().hide_cursor() {
                    painter.rect_stroke(egui::Rect::from_min_size(cursor, egui::vec2(char_width, row_height)), 0.0, egui::Stroke::new(1.0, egui::Color32::LIGHT_BLUE), egui::StrokeKind::Inside);
                }
            }
        });
    open
}

fn dispatch_terminal_input(sessions: &[Shell], focus: Option<egui::Id>, events: &[egui::Event]) {
    let Some(shell) = sessions.iter().find(|shell| {
        focus.is_some() && shell.focus_id == focus && shell.ready && !shell.closed && shell.prompt.is_none()
    }) else { return; };
    let has_paste = events.iter().any(|event| matches!(event, egui::Event::Paste(_)));
    for event in events {
        let bytes = match event {
            egui::Event::Text(text) => Some(text.as_bytes().to_vec()),
            egui::Event::Paste(text) => Some(terminal_paste(text, shell.parser.screen().bracketed_paste())),
            egui::Event::Key { key: egui::Key::V, pressed: true, modifiers, .. } if modifiers.ctrl && has_paste => None,
            egui::Event::Key { key, pressed: true, modifiers, .. } => terminal_key(*key, *modifiers, shell.parser.screen().application_cursor()),
            _ => None,
        };
        if let Some(bytes) = bytes { let _ = shell.tx.send(Input::Data(bytes)); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_shell(id: u64) -> (Shell, mpsc::Receiver<Input>) {
        let (tx, input) = mpsc::channel();
        let (_events, rx) = mpsc::channel();
        (Shell {
            id, server: "test (192.0.2.1)".into(), tx, rx: Mutex::new(rx),
            parser: vt100::Parser::new(INITIAL_ROWS.try_into().unwrap(), INITIAL_COLS.try_into().unwrap(), 2000),
            size: (INITIAL_ROWS, INITIAL_COLS), prompt: None, focus_id: None, closed: false, ready: true,
        }, input)
    }

    #[test]
    fn closing_one_terminal_keeps_other_sessions_independent() {
        let (first, first_input) = test_shell(0);
        let (second, second_input) = test_shell(1);
        let mut terminals = TerminalModal { sessions: vec![first, second], next_id: 2 };
        terminals.sessions[0].parser.process(b"first output");
        terminals.sessions[1].parser.process(b"second output");
        assert_ne!(
            egui::Id::new(("ssh_terminal_window", terminals.sessions[0].id)),
            egui::Id::new(("ssh_terminal_window", terminals.sessions[1].id)),
        );
        terminals.sessions.retain(|shell| shell.id != 0);
        assert!(matches!(first_input.try_recv(), Ok(Input::Close)));
        assert!(matches!(second_input.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert_eq!(terminals.sessions[0].parser.screen().contents(), "second output");
        terminals.sessions[0].tx.send(Input::Data(b"ls\r".to_vec())).unwrap();
        assert!(matches!(second_input.try_recv(), Ok(Input::Data(data)) if data == b"ls\r"));
        terminals.sessions.clear();
        assert!(matches!(second_input.try_recv(), Ok(Input::Close)));
    }

    #[test]
    fn input_is_sent_only_to_the_focused_terminal() {
        let (mut first, first_input) = test_shell(0);
        let (mut second, second_input) = test_shell(1);
        let first_id = egui::Id::new("first_terminal_input");
        let second_id = egui::Id::new("second_terminal_input");
        first.focus_id = Some(first_id);
        second.focus_id = Some(second_id);
        let sessions = vec![first, second];
        let events = [egui::Event::Text("command".into())];
        dispatch_terminal_input(&sessions, Some(first_id), &events);
        assert!(matches!(first_input.try_recv(), Ok(Input::Data(data)) if data == b"command"));
        assert!(matches!(second_input.try_recv(), Err(mpsc::TryRecvError::Empty)));
        dispatch_terminal_input(&sessions, Some(second_id), &events);
        assert!(matches!(second_input.try_recv(), Ok(Input::Data(data)) if data == b"command"));
        assert!(matches!(first_input.try_recv(), Err(mpsc::TryRecvError::Empty)));
        dispatch_terminal_input(&sessions, None, &events);
        assert!(matches!(first_input.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert!(matches!(second_input.try_recv(), Err(mpsc::TryRecvError::Empty)));
    }

    #[test]
    fn keyboard_focus_can_switch_between_terminal_widgets() {
        let ctx = egui::Context::default();
        let frame = |events: Vec<egui::Event>| {
            let mut responses = Vec::new();
            let input = egui::RawInput { events, ..Default::default() };
            let _ = ctx.run_ui(input, |ui| {
                for id in [0, 1] {
                    ui.push_id(("ssh_terminal_window", id), |ui| {
                        let (_, response) = ui.allocate_exact_size(egui::vec2(200.0, 100.0), egui::Sense::click());
                        terminal_has_focus(ui, &response);
                        responses.push((response.id, response.rect));
                    });
                }
            });
            responses
        };
        let responses = frame(vec![]);
        let click = |position, pressed| egui::Event::PointerButton {
            pos: position, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        for index in [0, 1, 0] {
            let position = responses[index].1.center();
            frame(vec![egui::Event::PointerMoved(position), click(position, true)]);
            frame(vec![click(position, false)]);
            frame(vec![]);
            assert!(ctx.memory(|memory| memory.has_focus(responses[index].0)));
            assert!(!ctx.memory(|memory| memory.has_focus(responses[1 - index].0)));
        }
    }

    #[test]
    fn navigation_keys_keep_terminal_focus_without_trapping_other_widgets() {
        let ctx = egui::Context::default();
        let mut input_text = String::new();
        let mut frame = |events: Vec<egui::Event>| {
            let mut terminal = (egui::Id::NULL, egui::Rect::NOTHING);
            let mut other = (egui::Id::NULL, egui::Rect::NOTHING);
            let input = egui::RawInput { events, ..Default::default() };
            let _ = ctx.run_ui(input, |ui| {
                let (_, response) = ui.allocate_exact_size(egui::vec2(200.0, 100.0), egui::Sense::click());
                terminal = (response.id, response.rect);
                terminal_has_focus(ui, &response);
                let edit = ui.text_edit_singleline(&mut input_text);
                other = (edit.id, edit.rect);
            });
            (terminal, other)
        };
        let (terminal, other) = frame(vec![]);
        let click = |position, pressed| egui::Event::PointerButton {
            pos: position, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(terminal.1.center()), click(terminal.1.center(), true)]);
        frame(vec![click(terminal.1.center(), false)]);
        // egui applies a focus lock after the widget has held focus for a frame.
        frame(vec![]);
        assert!(ctx.memory(|memory| memory.has_focus(terminal.0)));
        for key in [egui::Key::ArrowUp, egui::Key::ArrowDown, egui::Key::ArrowLeft,
            egui::Key::ArrowRight, egui::Key::Tab, egui::Key::Escape] {
            frame(vec![egui::Event::Key {
                key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
            assert!(ctx.memory(|memory| memory.has_focus(terminal.0)), "focus was lost on {key:?}");
        }
        frame(vec![egui::Event::PointerMoved(other.1.center()), click(other.1.center(), true)]);
        frame(vec![click(other.1.center(), false)]);
        assert!(ctx.memory(|memory| memory.has_focus(other.0)));
    }
    #[test] fn navigation_and_control_keys_are_encoded() {
        assert_eq!(terminal_key(egui::Key::ArrowUp, egui::Modifiers::NONE, false).unwrap(), b"\x1b[A");
        assert_eq!(terminal_key(egui::Key::ArrowLeft, egui::Modifiers::NONE, false).unwrap(), b"\x1b[D");
        assert_eq!(terminal_key(egui::Key::C, egui::Modifiers::CTRL, false).unwrap(), [3]);
        assert_eq!(terminal_key(egui::Key::ArrowUp, egui::Modifiers::NONE, true).unwrap(), b"\x1bOA");
    }
    #[test] fn supports_bracketed_paste() {
        assert_eq!(terminal_paste("hello", true), b"\x1b[200~hello\x1b[201~");
        assert_eq!(terminal_paste("hello", false), b"hello");
    }
    #[test] fn terminal_renders_cursor_moves_and_resizes() {
        let mut parser = vt100::Parser::new(3.try_into().unwrap(), 10.try_into().unwrap(), 0);
        parser.process(b"abc\x1b[2DXY");
        assert_eq!(parser.screen().contents(), "aXY");
        parser.set_size(5.try_into().unwrap(), 20.try_into().unwrap());
        assert_eq!(parser.screen().size(), (5.try_into().unwrap(), 20.try_into().unwrap()));
    }
    #[test] fn preserves_early_input_size_and_honors_close() {
        let (tx, rx) = mpsc::channel();
        let mut pending = VecDeque::new();
        let mut size = None;
        tx.send(Input::Data(b"hello\n".to_vec())).unwrap();
        tx.send(Input::Resize(30, 100)).unwrap();
        assert!(collect_input(&rx, &mut pending, &mut size));
        assert_eq!(pending.into_iter().collect::<Vec<_>>(), b"hello\n");
        assert_eq!(size, Some((30, 100)));
        tx.send(Input::Close).unwrap();
        assert!(!collect_input(&rx, &mut VecDeque::new(), &mut size));
    }
}
