#![allow(dead_code, unused_imports)]

use std::{
    cell::{Ref, RefCell, RefMut}, cmp, collections::VecDeque, io, range::Range, rc::Rc,
};

use crate::{buffer::Buffer, util::{BoundedDeque, Direction, LineIndex}};
use render::DisplayLine;
use line_window::{LineWindow, JumpRequirement};

mod render;
mod line_window;

pub type SharedBuffer = Rc<RefCell<Buffer>>;

pub enum LineWrap {
    Disabled,
    HardWrap,
    SoftWrap,
}
pub struct WindowConfig {
    pub line_numbers: bool,
    pub wrap: LineWrap,
}

pub struct Window {
    buffer: SharedBuffer,
    config: WindowConfig,
    message: String,

    width: usize,
    height: usize,

    first_index: Option<LineIndex>,
    entries: BoundedDeque<LineEntry>,
    cursor: usize,      // index of entries
}

struct LineEntry {
    offset: usize,
    rendered: Option<DisplayLine>
}

impl LineEntry {
    fn new(offset: usize) -> Self {
        Self {
            offset,
            rendered: None
        }
    }
}

pub enum Motion {
    Up(usize),
    Down(usize),
    Left(usize),
    Right(usize),
    PageUp,
    PageDown,
    JumpLineBegin,
    JumpLineEnd,
    JumpColBegin,
    JumpColEnd,
}

impl Window {
    const LINE_CACHE_CAPACITY: usize = 513;

    pub fn new(buffer: Buffer, config: WindowConfig) -> Self {
        let buffer = Rc::new(RefCell::new(buffer));
        let message = buffer.borrow().source_name().to_owned();

        Self {
            buffer,
            config,
            message,
            width: 0,
            height: 0,
            cursor: 0,
            first_index: None,
            entries: BoundedDeque::with_capacity(Self::LINE_CACHE_CAPACITY)
        }
    }

    pub fn buffer(&self) -> Ref<'_, Buffer> { self.buffer.borrow() }
    pub fn buffer_mut(&self) -> RefMut<'_, Buffer> { self.buffer.borrow_mut() }

    pub fn config(&mut self) -> &mut WindowConfig { &mut self.config }

    pub fn width(&self) -> usize { self.width }
    pub fn height(&self) -> usize { self.height }

    pub fn visible_lines(&self) -> DisplayLine {
        todo!()
    }

    pub fn set_size(&mut self, width: u32, height: u32) {
        self.width = width as usize;
        self.height = height as usize;
    }

    pub fn on_motion(&mut self, op: Motion) -> io::Result <()>{
        let line_numbers = self.config.line_numbers;
        let half_page = self.height / 2;

        match op {
            Motion::Up(n) => self.scroll_up(n)?,
            Motion::PageUp => self.scroll_up(half_page)?,
            Motion::Down(n) => self.scroll_down(n)?,
            Motion::PageDown => self.scroll_down(half_page)?,
            Motion::Left(n) => {
                todo!()
            }
            Motion::Right(n) => todo!(),

            Motion::JumpLineBegin => {

            }

            Motion::JumpLineEnd if line_numbers => {
                todo!()
            }

            Motion::JumpLineEnd => {
                todo!()
            }

            Motion::JumpColBegin => {
                todo!()
            }
            Motion::JumpColEnd => {
                todo!()
            }
        }

        Ok(())
    }

    fn buffer_cloned(&self) -> SharedBuffer {
        self.buffer.clone()
    }

    fn get_entry(&self, line: LineIndex) -> Option<&LineEntry> {
        let first = self.first_index?;
        if line >= first {
            self.entries.get(line - first)
        } else {
            None
        }
    }

    fn entries_range(&self) -> Option<Range<usize>> {
        self.first_index.map(|first| Range::from(
            first..(first + self.entries.len()).saturating_sub(1)
        ))
    }

    fn line_index_to_cursor(&self, line: LineIndex) -> Option<usize> {
        self.entries_range()
            .filter(|r| r.contains(&line))
            .map(|r| line - r.start)
    }

    fn push_back(&mut self, offset: usize) -> bool {
        if self.entries.push_back(LineEntry::new(offset)).is_some() {
            if let Some(first) = &mut self.first_index {
                *first += 1;
            }
            true
        } else {
            false
        }
    }

    fn push_front(&mut self, offset: usize) -> bool {
        if let Some(first) = &mut self.first_index {
            *first -= 1;
        }
        self.entries.push_front(LineEntry::new(offset)).is_some()
    }

    fn reset_from_start(&mut self, line: LineIndex) {
        self.entries.clear();
        self.first_index = Some(line);
        self.push_back(line);
    }

    fn scroll_up(&mut self, n: usize) -> io::Result<()> {
        debug_assert!(!self.entries.is_empty());

        let buf = self.buffer_cloned();
        let mut buf = buf.borrow_mut();

        let nlines = n.saturating_sub(self.cursor);
        let front_offset = self.entries.front().unwrap().offset;

        let lines = buf.require_prev_lines(front_offset, nlines)?;
        let pushed = lines.len();

        for (off, _text) in lines {
            self.push_front(off);
            //TODO: render text
        }

        self.cursor = self.cursor.saturating_sub(n - pushed);

        Ok(())
    }

    fn scroll_down(&mut self, n: usize) -> io::Result<()> {
        debug_assert!(!self.entries.is_empty());

        let buf = self.buffer_cloned();
        let mut buf = buf.borrow_mut();

        let nlines = n.saturating_sub(self.entries.len() - self.cursor - 1);
        let back_offset = self.entries.back().unwrap().offset;

        let lines = buf.require_next_lines_inclusive(back_offset, nlines)?;
        let mut scroll_count = 0usize;

        for (off, _text) in lines {
            scroll_count += self.push_back(off) as usize;
            //TODO: render text
        }

        self.cursor = (self.cursor + n - scroll_count).min(self.entries.len() - 1);

        Ok(())
    }

    fn jump_to_end(&mut self) -> io::Result<()> {
        Ok(())
    }
    
    fn jump_to(&mut self, line: LineIndex) -> io::Result<()> {
        let Some((line_start, line_end)) = self.find_line_offset(line)? else {
            return Ok(());
        };

        let buf = self.buffer_cloned();
        let mut buf = buf.borrow_mut();

        let Some(Range { start , end }) = self.entries_range() else {
            self.reset_from_start(line);
            let lines = buf.require_next_lines_inclusive(line_start, self.height)?;
            for (off, _text) in lines {
                self.push_back(off);
                // TODO: render text
            }
            return Ok(())
        };

        // TODO: 

        Ok(())
    }

    fn find_line_offset(&mut self, line: LineIndex) -> io::Result<Option<(usize, usize)>> {
        let buf = self.buffer_cloned();
        let mut buf = buf.borrow_mut();

        let Some(first) = self.first_index else {
            return Ok(buf.next_nth_line_offset(0, line)?);
        };

        let last = first + self.entries.len().saturating_sub(2);
        if line < first {
            buf.prev_nth_line_offset(first, first - line)
        } else if line >= last {
            buf.next_nth_line_offset(last, line - last)
        } else {
            Ok(self.get_entry(line).map(|e| e.offset)
                .zip(self.get_entry(line + 1).map(|e| e.offset)))
        }
    }
}

