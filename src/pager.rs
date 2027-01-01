use std::io;

use crate::{
    input::TextInput,
    search::SearchState,
    terminal::ScreenSize,
    util::Direction,
    window::{Motion, Window},
};

pub struct Pager {
    windows: Vec<Window>,
    active_window: usize,

    screen_width: usize,
    screen_height: usize,

    text_input: Option<TextInput>,
    search_state: Option<SearchState>,

    should_quit: bool,
}

pub enum Mode<'a> {
    Normal,
    TextInput(&'a mut TextInput),
    Search,
}

pub enum PagerAction {
    PagerQuit,

    Scroll(Motion),

    EnterTextInput(TextInput),
    ExitTextInput,

    EnterSearch(Direction),
    ExitSearch,
    NextMatch,
    PrevMatch,
}

impl Pager {
    pub fn new(
        window: Window,
        ScreenSize { width, height }: ScreenSize,
    ) -> Self {
        Self {
            windows: vec![window],
            active_window: 0,
            screen_width: width as usize,
            screen_height: height as usize,
            text_input: None,
            search_state: None,
            should_quit: false,
        }
    }

    pub fn should_quit(&self) -> bool { self.should_quit }
    pub fn screen_width(&self) -> usize { self.screen_width }
    pub fn screen_height(&self) -> usize { self.screen_height }
    pub fn window(&self) -> &Window { &self.windows[self.active_window] }
    pub fn window_mut(&mut self) -> &mut Window {
        &mut self.windows[self.active_window]
    }

    pub fn set_screen_size(
        &mut self,
        ScreenSize { width, height }: ScreenSize,
    ) {
        self.screen_width = width as usize;
        self.screen_height = height as usize;
    }

    pub fn mode<'a>(&'a mut self) -> Mode<'a> {
        if let Some(text_input) = &mut self.text_input {
            Mode::TextInput(text_input)
        } else if self.search_state.is_some() {
            Mode::Search
        } else {
            Mode::Normal
        }
    }

    pub fn handle_action(&mut self, action: PagerAction) -> io::Result<()> {
        match action {
            PagerAction::PagerQuit => self.should_quit = true,
            PagerAction::Scroll(op) => self.window_mut().on_motion(op)?,
            PagerAction::EnterTextInput(input) => self.text_input = Some(input),
            PagerAction::ExitTextInput => self.text_input = None,
            PagerAction::EnterSearch(dir) => {
                todo!()
            }
            PagerAction::ExitSearch => self.search_state = None,
            PagerAction::NextMatch => {
                todo!()
            }
            PagerAction::PrevMatch => {
                todo!()
            }
        }

        Ok(())
    }

}
