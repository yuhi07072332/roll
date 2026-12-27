use crate::{
    input::TextInput, search::SearchState, terminal::ScreenSize, window::Window,
};

pub struct Pager {
    windows: Vec<Window>,
    active_window: usize,

    pub screen_width: usize,
    pub screen_height: usize,

    pub mode: Mode,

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
            should_quit: false,
        }
    }

    pub fn window(&self) -> &Window { &self.windows[self.active_window] }

    pub fn window_mut(&mut self) -> &mut Window {
        &mut self.windows[self.active_window]
    }
}

pub enum Mode {
    Normal,
    TextInput(TextInput),
    Search(SearchState),
}
