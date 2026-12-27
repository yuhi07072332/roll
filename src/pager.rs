use crate::{
    input::TextInput, search::SearchState, terminal::ScreenSize, window::Window,
};

pub enum Mode {
    Normal,
    TextInput,
    Search,
}

pub struct Pager {
    windows: Vec<Window>,
    active_window: usize,

    pub screen_width: usize,
    pub screen_height: usize,

    pub mode: Mode,
    pub text_input: Option<TextInput>,
    pub search_state: Option<SearchState>,

    pub should_quit: bool,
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
            mode: Mode::Normal,
            text_input: None,
            search_state: None,
            should_quit: false,
        }
    }

    pub fn window(&self) -> &Window { &self.windows[self.active_window] }

    pub fn window_mut(&mut self) -> &mut Window {
        &mut self.windows[self.active_window]
    }
}

