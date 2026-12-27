use crossterm::event::{
    Event::{self},
    KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind,
};

use SpecialKey::*;

use crate::{pager::Mode, util::Direction, window::ScrollOp};

pub enum Action {
    PagerQuit,
    PagerInputMode,

    Scroll(ScrollOp),

    ExitTextInput,

    EnterSearchInput(TextInput),
    EnterSearch(Direction),
    ExitSearch,
    NextMatch,
    PrevMatch,
}

pub fn on_user_input_event(
    ev: Event,
    mode: &Mode,
    text_input: Option<&mut TextInput>,
) -> Option<Action> {
    match ev {
        Event::Key(key) => on_key_event(Key::new(key), mode, text_input),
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
            Direction::Backward => "?"
        };
        Self::new(TextInputAction::Search(dir), Some(prefix.into()))
    }

    fn new(action: TextInputAction, prefix: Option<String>) -> Self {
        Self {
            content: String::new(),
            prefix,
            action
        }
    }

    fn on_input_submit(&self) -> Action {
        match &self.action {
            TextInputAction::Search(dir) => Action::EnterSearch(*dir)
        }
    }

    fn on_key_event(&mut self, key: Key) -> Option<Action> {
        match key {
            Key::Sp(Enter) => Some(self.on_input_submit()),
            Key::Sp(Esc) => Some(Action::ExitTextInput),
            Key::Sp(Backspace) => {
                self.content.pop().is_none().then_some(Action::ExitTextInput)
            }
            Key::Char(c) => {
                self.content.push(c);
                None
            }
            _ => None,
        }
    }

}

fn on_key_event(
    key: Key,
    mode: &Mode,
    text_input: Option<&mut TextInput>,
) -> Option<Action> {
    Some(match (mode, key) {
        (Mode::Normal | Mode::Search, Key::Char('q')) => Action::PagerQuit,
        (Mode::Normal, Key::Sp(Esc)) => Action::PagerQuit,

        /* _____ Scroll _____ */
        (
            Mode::Normal | Mode::Search,
            Key::Char('j') | Key::Sp(Down) | Key::Sp(Enter),
        ) => Action::Scroll(ScrollOp::Up(1)),

        (Mode::Normal | Mode::Search, Key::Char('k') | Key::Sp(Up)) => {
            Action::Scroll(ScrollOp::Up(1))
        }

        (Mode::Normal | Mode::Search, Key::Char('l') | Key::Sp(Right)) => {
            Action::Scroll(ScrollOp::Right(1))
        }

        (Mode::Normal | Mode::Search, Key::Char('h') | Key::Sp(Left)) => {
            Action::Scroll(ScrollOp::Left(1))
        }

        (
            Mode::Normal | Mode::Search,
            Key::CtrlChar('d') | Key::Sp(PageDown),
        ) => Action::Scroll(ScrollOp::PageDown),

        (
            Mode::Normal | Mode::Search,
            Key::CtrlChar('u') | Key::Sp(PageUp),
        ) => Action::Scroll(ScrollOp::PageUp),

        (Mode::Normal | Mode::Search, Key::Sp(Home)) => {
            Action::Scroll(ScrollOp::ColBegin)
        }

        (Mode::Normal | Mode::Search, Key::Sp(End)) => {
            Action::Scroll(ScrollOp::ColEnd)
        }

        (Mode::Normal | Mode::Search, Key::Char('g')) => {
            Action::Scroll(ScrollOp::LineBegin)
        }

        (Mode::Normal | Mode::Search, Key::Char('G')) => {
            Action::Scroll(ScrollOp::LineEnd)
        }

        /* _____ Text Input _____*/
        (Mode::TextInput, key) if let Some(text_input) = text_input => {
            return text_input.on_key_event(key)
        }

        /* _____ Search _____ */
        (Mode::Normal | Mode::Search, Key::Char('/')) => {
            Action::EnterSearchInput(
                TextInput::with_search(Direction::Forward)
            )
        }

        (Mode::Normal | Mode::Search, Key::Char('?')) => {
            Action::EnterSearchInput(
                TextInput::with_search(Direction::Backward)
            )
        }

        (Mode::Search, Key::Char('n')) => Action::NextMatch,
        (Mode::Search, Key::Char('p')) => Action::PrevMatch,
        (Mode::Search, Key::Sp(Esc)) => Action::ExitSearch,

        _ => return None,
    })
}


fn on_mouse_event(mouse: MouseEvent, mode: &Mode) -> Option<Action> {
    let MouseEvent { kind, .. } = mouse;

    Some(match (mode, kind) {
        (_, MouseEventKind::ScrollDown) => Action::Scroll(ScrollOp::Down(3)),
        (_, MouseEventKind::ScrollUp) => Action::Scroll(ScrollOp::Up(3)),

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
