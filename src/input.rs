use crossterm::event::{
    Event::{self},
    KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind,
};

use SpecialKey::*;

use crate::{pager::PagerAction, util::Direction, window::ScrollOp};

pub enum Mode<'a> {
    Normal,
    TextInput(&'a mut TextInput),
    Search,
}

pub fn on_user_input_event(ev: Event, mode: Mode) -> Option<PagerAction> {
    match ev {
        Event::Key(key) => on_key_event(Key::new(key), mode),
        Event::Mouse(mouse) => on_mouse_event(mouse, mode),
        _ => None,
    }
}

pub struct TextInput {
    content: String,
    prefix: Option<String>,
    action: TextInputAction,
}

enum TextInputAction {
    Search(Direction),
}

impl TextInput {
    fn with_search(dir: Direction) -> Self {
        let prefix = match dir {
            Direction::Forward => "/",
            Direction::Backward => "?",
        };
        Self::new(TextInputAction::Search(dir), Some(prefix.into()))
    }

    fn new(action: TextInputAction, prefix: Option<String>) -> Self {
        Self {
            content: String::new(),
            prefix,
            action,
        }
    }

    fn on_input_submit(&self) -> PagerAction {
        match &self.action {
            TextInputAction::Search(dir) => PagerAction::EnterSearch(*dir),
        }
    }

    fn on_key_event(&mut self, key: Key) -> Option<PagerAction> {
        match key {
            Key::Sp(Enter) => Some(self.on_input_submit()),
            Key::Sp(Esc) => Some(PagerAction::ExitTextInput),
            Key::Sp(Backspace) => self
                .content
                .pop()
                .is_none()
                .then_some(PagerAction::ExitTextInput),
            Key::Char(c) => {
                self.content.push(c);
                None
            }
            _ => None,
        }
    }
}

fn on_key_event(key: Key, mode: Mode) -> Option<PagerAction> {
    Some(match (mode, key) {
        (Mode::Normal | Mode::Search, Key::Char('q')) => PagerAction::PagerQuit,
        (Mode::Normal, Key::Sp(Esc)) => PagerAction::PagerQuit,

        /* _____ Scroll _____ */
        (
            Mode::Normal | Mode::Search,
            Key::Char('j') | Key::Sp(Down) | Key::Sp(Enter),
        ) => PagerAction::Scroll(ScrollOp::Up(1)),

        (Mode::Normal | Mode::Search, Key::Char('k') | Key::Sp(Up)) => {
            PagerAction::Scroll(ScrollOp::Up(1))
        }

        (Mode::Normal | Mode::Search, Key::Char('l') | Key::Sp(Right)) => {
            PagerAction::Scroll(ScrollOp::Right(1))
        }

        (Mode::Normal | Mode::Search, Key::Char('h') | Key::Sp(Left)) => {
            PagerAction::Scroll(ScrollOp::Left(1))
        }

        (
            Mode::Normal | Mode::Search,
            Key::CtrlChar('d') | Key::Sp(PageDown),
        ) => PagerAction::Scroll(ScrollOp::PageDown),

        (Mode::Normal | Mode::Search, Key::CtrlChar('u') | Key::Sp(PageUp)) => {
            PagerAction::Scroll(ScrollOp::PageUp)
        }

        (Mode::Normal | Mode::Search, Key::Sp(Home)) => {
            PagerAction::Scroll(ScrollOp::ColBegin)
        }

        (Mode::Normal | Mode::Search, Key::Sp(End)) => {
            PagerAction::Scroll(ScrollOp::ColEnd)
        }

        (Mode::Normal | Mode::Search, Key::Char('g')) => {
            PagerAction::Scroll(ScrollOp::LineBegin)
        }

        (Mode::Normal | Mode::Search, Key::Char('G')) => {
            PagerAction::Scroll(ScrollOp::LineEnd)
        }

        /* _____ Text Input _____*/
        (Mode::TextInput(input), key) => return input.on_key_event(key),

        /* _____ Search _____ */
        (Mode::Normal | Mode::Search, Key::Char('/')) => {
            PagerAction::EnterTextInput(TextInput::with_search(
                Direction::Forward,
            ))
        }

        (Mode::Normal | Mode::Search, Key::Char('?')) => {
            PagerAction::EnterTextInput(TextInput::with_search(
                Direction::Backward,
            ))
        }

        (Mode::Search, Key::Char('n')) => PagerAction::NextMatch,
        (Mode::Search, Key::Char('p')) => PagerAction::PrevMatch,
        (Mode::Search, Key::Sp(Esc)) => PagerAction::ExitSearch,

        _ => return None,
    })
}

fn on_mouse_event(mouse: MouseEvent, mode: Mode) -> Option<PagerAction> {
    let MouseEvent { kind, .. } = mouse;

    Some(match (mode, kind) {
        (_, MouseEventKind::ScrollDown) => {
            PagerAction::Scroll(ScrollOp::Down(3))
        }
        (_, MouseEventKind::ScrollUp) => PagerAction::Scroll(ScrollOp::Up(3)),

        _ => return None,
    })
}

#[derive(Debug, Clone, Copy)]
enum Key {
    Char(char),
    CtrlChar(char),

    Sp(SpecialKey),

    Ctrl(SpecialKey),
    Shift(SpecialKey),

    Unknown,
}

#[derive(Debug, Clone, Copy)]
enum SpecialKey {
    Esc,
    Enter,
    Backspace,
    Up,
    Down,
    Left,
    Right,
    PageDown,
    PageUp,
    Home,
    End,
}

impl Key {
    fn new(key_event: KeyEvent) -> Key {
        let KeyEvent {
            code, modifiers, ..
        } = key_event;

        match code {
            KeyCode::Char(c) => match modifiers {
                KeyModifiers::NONE | KeyModifiers::SHIFT => Key::Char(c),
                KeyModifiers::CONTROL => Key::CtrlChar(c),
                _ => Key::Unknown,
            },
            code => {
                let Some(sp) = SpecialKey::new(code) else {
                    return Key::Unknown;
                };

                match modifiers {
                    KeyModifiers::NONE => Key::Sp(sp),
                    KeyModifiers::CONTROL => Key::Ctrl(sp),
                    KeyModifiers::SHIFT => Key::Shift(sp),
                    _ => Key::Unknown,
                }
            }
        }
    }
}

impl SpecialKey {
    fn new(code: KeyCode) -> Option<SpecialKey> {
        match code {
            KeyCode::Esc => Some(SpecialKey::Esc),
            KeyCode::Enter => Some(SpecialKey::Enter),
            KeyCode::Backspace => Some(SpecialKey::Backspace),
            KeyCode::Up => Some(SpecialKey::Up),
            KeyCode::Down => Some(SpecialKey::Down),
            KeyCode::Left => Some(SpecialKey::Left),
            KeyCode::Right => Some(SpecialKey::Right),
            KeyCode::PageUp => Some(SpecialKey::PageUp),
            KeyCode::PageDown => Some(SpecialKey::PageDown),
            KeyCode::Home => Some(SpecialKey::Home),
            KeyCode::End => Some(SpecialKey::End),
            _ => None,
        }
    }
}
