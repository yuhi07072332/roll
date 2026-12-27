use crossterm::event::{
    Event::{self, Mouse},
    KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind,
};

use SpecialKey::*;

use crate::{pager::Mode, util::Direction, window::ScrollOp};

enum TextInputAction {
    Search(Direction),
}

pub struct TextInput {
    content: String,
    prefix: Option<String>,
    action: TextInputAction,
}

pub enum Action {
    PagerQuit,
    PagerInputMode,

    Scroll(ScrollOp),

    TextInputSubmit,
    TextInputCancel,

    EnterSearchInput(Direction),
    EnterSearch(Direction),
    ExitSearch,
    NextMatch,
    PrevMatch,

    TextInputAction(TextInputAction),
}

pub fn on_terminal_input(ev: Event, mode: &Mode) -> Option<Action> {
    match ev {
        Event::Key(key) => on_terminal_key_input(Key::new(key), mode),
        Event::Mouse(mouse) => on_terminal_mouse_input(mouse, mode),
        _ => None,
    }
}

fn on_terminal_key_input(key: Key, mode: &Mode) -> Option<Action> {
    Some(match (mode, key) {
        (Mode::Normal | Mode::Search(_), Key::Char('q')) => Action::PagerQuit,
        (Mode::Normal, Key::Sp(Esc)) => Action::PagerQuit,

        /* _____ Scroll _____ */
        (
            Mode::Normal | Mode::Search(_),
            Key::Char('j') | Key::Sp(Down) | Key::Sp(Enter),
        ) => Action::Scroll(ScrollOp::Up(1)),

        (Mode::Normal | Mode::Search(_), Key::Char('k') | Key::Sp(Up)) => {
            Action::Scroll(ScrollOp::Up(1))
        }

        (Mode::Normal | Mode::Search(_), Key::Char('l') | Key::Sp(Right)) => {
            Action::Scroll(ScrollOp::Right(1))
        }

        (Mode::Normal | Mode::Search(_), Key::Char('h') | Key::Sp(Left)) => {
            Action::Scroll(ScrollOp::Left(1))
        }

        (
            Mode::Normal | Mode::Search(_),
            Key::CtrlChar('d') | Key::Sp(PageDown),
        ) => Action::Scroll(ScrollOp::PageDown),

        (
            Mode::Normal | Mode::Search(_),
            Key::CtrlChar('u') | Key::Sp(PageUp),
        ) => Action::Scroll(ScrollOp::PageUp),

        (Mode::Normal | Mode::Search(_), Key::Sp(Home)) => {
            Action::Scroll(ScrollOp::ColBegin)
        }

        (Mode::Normal | Mode::Search(_), Key::Sp(End)) => {
            Action::Scroll(ScrollOp::ColEnd)
        }

        (Mode::Normal | Mode::Search(_), Key::Char('g')) => {
            Action::Scroll(ScrollOp::LineBegin)
        }

        (Mode::Normal | Mode::Search(_), Key::Char('G')) => {
            Action::Scroll(ScrollOp::LineEnd)
        }

        /* _____ Text Input _____*/
        (Mode::TextInput(_), Key::Sp(Enter)) => {
            Action::TextInputSubmit
        }
        (Mode::TextInput(_), Key::Sp(Esc)) => {
            Action::TextInputCancel
        }
        (Mode::TextInput(_), Key::Sp(Backspace)) => {
            todo!()
        }

        /* _____ Search _____ */
        (Mode::Normal | Mode::Search(_), Key::Char('/')) => {
            Action::EnterSearchInput(Direction::Forward)
        }

        (Mode::Normal | Mode::Search(_), Key::Char('?')) => {
            Action::EnterSearchInput(Direction::Backward)
        }

        (Mode::Search(_), Key::Char('n')) => Action::NextMatch,
        (Mode::Search(_), Key::Char('p')) => Action::PrevMatch,
        (Mode::Search(_), Key::Sp(Esc)) => Action::ExitSearch,

        _ => return None,
    })
}

fn on_terminal_mouse_input(mouse: MouseEvent, mode: &Mode) -> Option<Action> {
    let MouseEvent { kind, .. } = mouse;

    Some(match (mode, kind) {
        (_, MouseEventKind::ScrollDown) => Action::Scroll(ScrollOp::Down(3)),
        (_, MouseEventKind::ScrollUp) => Action::Scroll(ScrollOp::Up(3)),

        _ => return None,
    })
}

#[derive(Debug, Clone, Copy)]
pub enum Key {
    Char(char),
    CtrlChar(char),

    Sp(SpecialKey),

    Ctrl(SpecialKey),
    Shift(SpecialKey),

    Unknown,
}

#[derive(Debug, Clone, Copy)]
pub enum SpecialKey {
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
    pub fn new(key_event: KeyEvent) -> Key {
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
