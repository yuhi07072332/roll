#![allow(dead_code, unused_imports)]

use std::{
    cell::{Ref, RefCell, RefMut}, cmp, collections::VecDeque, io, range::Range, rc::Rc,
};

use crate::{buffer::{Buffer, Line}, util::{BoundedDeque, Direction, LineIndex}};
use render::DisplayLine;

use CacheIndex::*;

mod render;

pub type SharedBuffer = Rc<RefCell<Buffer>>;

pub struct Window {
    buffer: SharedBuffer,
    config: WindowConfig,
    message: String,

    width: usize,
    height: usize,

    cache: LineCache,
    cursor: usize,      // index of LineWindow
}

pub enum LineWrap {
    Disabled,
    HardWrap,
    SoftWrap,
}
pub struct WindowConfig {
    pub line_numbers: bool,
    pub wrap: LineWrap,
}

pub enum Motion {
    Up(usize),
    Down(usize),
    Left(usize),
    Right(usize),
    PageUp,
    PageDown,
    Jump(LineIndex),
    JumpLineBegin,
    JumpLineEnd,
    JumpColBegin,
    JumpColEnd,
}

impl Window {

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
            cache: LineCache::new(),
        }
    }

    pub fn buffer(&self) -> Ref<'_, Buffer> { self.buffer.borrow() }
    pub fn buffer_mut(&self) -> RefMut<'_, Buffer> { self.buffer.borrow_mut() }

    pub fn config(&mut self) -> &mut WindowConfig { &mut self.config }

    pub fn width(&self) -> usize { self.width }
    pub fn height(&self) -> usize { self.height }

    pub fn render(&self) -> &[DisplayLine] {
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

            Motion::Jump(line) => {

            }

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

    fn scroll_up(&mut self, n: usize) -> io::Result<()> {
        let buf = self.buffer_cloned();
        let mut buf = buf.borrow_mut();

        let nlines = n.saturating_sub(self.cursor);
        let Some(front_offset) = self.cache.front_offset() else {
            return Ok(());
        };

        let lines = buf.require_prev_lines(front_offset, nlines)?;
        let pushed = lines.len();

        for line in lines.rev() {
            self.cache.push_front(line);
        }

        self.cursor = self.cursor.saturating_sub(n - pushed);

        Ok(())
    }

    fn scroll_down(&mut self, n: usize) -> io::Result<()> {
        let buf = self.buffer_cloned();
        let mut buf = buf.borrow_mut();

        let nlines = n.saturating_sub(self.cache.len() - self.cursor - 1);
        let Some(end_offset) = self.cache.end_offset() else {
            return Ok(());
        };

        let lines = buf.require_next_lines_inclusive(end_offset, nlines)?;
        let mut scroll_count = 0usize;

        for line in lines {
            scroll_count += self.cache.push_back(line) as usize;
        }

        self.cursor = (self.cursor + n - scroll_count).min(self.cache.len() - 1);

        Ok(())
    }

    fn jump_to_end(&mut self) -> io::Result<()> {
        Ok(())
    }
    
    fn jump_to(&mut self, index: LineIndex) -> io::Result<()> {
        let Some(Range{ start: line_start, end: line_end}) = self.find_line_offset(index)? else {
            return Ok(());
        };

        let buf = self.buffer_cloned();
        let mut buf = buf.borrow_mut();

        let Some(range) = self.cache.range() else {
            self.cache.reset(Some(index));
            let lines = buf.require_next_lines_inclusive(line_start, self.height)?;
            for line in lines {
                self.cache.push_back(line);
            }
            return Ok(())
        };

        if let Some(cursor) = self.cache.line_index_to_cursor(index) {
            self.cursor = cursor;
            return Ok(())
        }

        

        Ok(())
    }

    fn find_line_offset(&mut self, line: LineIndex) -> io::Result<Option<Range<usize>>> {
        let buf = self.buffer_cloned();
        let mut buf = buf.borrow_mut();

        let Some(range) = self.cache.range() else {
            return buf.next_nth_line_offset_inclusive(0, line);
        };

        if range.contains(&line) {
            return Ok(self.cache.line_offset(Abs(line)))
        }

        if line < range.start {
            let front_offset = self.cache.front_offset().unwrap();
            buf.prev_nth_line_offset(front_offset, range.start - line)
        } else {
            let end_offset = self.cache.end_offset().unwrap();
            buf.next_nth_line_offset_inclusive(end_offset, line - range.end)
        }
    }
}

#[derive(Debug)]
struct LineEntry {
    /// Offset of the line start.
    start_offset: usize,
    rendered: Option<DisplayLine>
}

impl LineEntry {
    fn new(start_offset: usize) -> Self {
        Self {
            start_offset,
            rendered: None
        }
    }
}

/// A bounded cache of consecutive [`LineEntry`]s.
///
/// Each [`LineEntry`] stores the offset of the line start and 
/// an optional [`DisplayLine`].
///
/// If `first_index` is `Some`, the absolute line indices are known.
///
/// ```text
/// len: 4  (4 entries)
/// first_index: 5
/// 
/// |----- 5 -----|----- 6 -----|----- 7 -----|----- 8 -----|
/// ^             ^             ^             ^             ^
/// entries[0]    entries[1]    entries[2]    entries[3]    end_offset
///
/// ```
#[derive(Debug)]
struct LineCache {
    entries: BoundedDeque<LineEntry>,
    first_index: Option<LineIndex>,
    end_offset: usize,
}

#[derive(Debug, Clone, Copy)]
enum CacheIndex {
    Abs(LineIndex),
    Rel(LineIndex),
}

enum JumpRequirement {
    FromFront,
    FromBack,
    From0
}

impl LineCache {
    const CACHE_CAPACITY: usize = 512;

    fn new() -> Self {
        Self {
            entries: BoundedDeque::with_capacity(Self::CACHE_CAPACITY),
            first_index: Some(0),
            end_offset: 0,
        }
    }

    fn len(&self) -> usize { self.entries.len() }
    fn is_empty(&self) -> bool { self.entries.is_empty() }

    fn front_offset(&self) -> Option<usize> {
        self.entries.front().map(|e| e.start_offset)
    }

    fn end_offset(&self) -> Option<usize> { 
        (!self.is_empty()).then_some(self.end_offset)
    }

    fn get(&self, index: CacheIndex) -> Option<&LineEntry> {
        self.entries.get(self.to_rel(index)?)
    }

    fn line_start(&self, index: CacheIndex) -> Option<usize> {
        self.get(index).map(|e| e.start_offset )
    }

    fn line_end(&self, index: CacheIndex) -> Option<usize> {
        Some(match self.to_rel(index)? {
            n if n == self.len() - 1 => self.end_offset,
            n => self.entries[n + 1].start_offset
        })
    }

    fn line_offset(&self, index: CacheIndex) -> Option<Range<usize>> {
        self.line_start(index)
            .zip(self.line_end(index))
            .map(|(start, end)| Range::from(start..end))
    }

    fn range(&self) -> Option<Range<LineIndex>> {
        self.first_index.map(|first| Range::from(
            first..first + self.len()
        ))
    }

    fn line_index_to_cursor(&self, index: LineIndex) -> Option<usize> {
        self.range()
            .filter(|r| r.contains(&index))
            .map(|r| index - r.start)
    }

    fn reset(&mut self, first_index: Option<usize>) {
        self.entries.clear();
        self.first_index = first_index;
        self.end_offset = 0;
    }

    fn push_back(&mut self, line: Line<'_>) -> bool {
        let (Range { start, end }, _) = line;

        if !self.is_empty() {
            assert_eq!(
                start, self.end_offset,
                "LineCache::push_back(): expected a line starts with {}, got {start}",
                self.end_offset
            );
        }

        self.end_offset = end;
        if self.entries.push_back(LineEntry::new(start)).is_some() {
            if let Some(first) = &mut self.first_index {
                *first += 1;
            }
            true
        } else {
            false
        }
    }

    fn push_front(&mut self, line: Line<'_>) -> bool {
        let (Range { start, end}, _) = line;

        if let Some(front_off) = self.entries.get(0).map(|e| e.start_offset) {
            assert_eq!(
                end, front_off,
                "LineCache::push_front(): expected a line ends with {front_off}, got {end}"
            );
        }

        if let Some(first) = &mut self.first_index {
            *first -= 1;
        }
        if let Some(popped) = self.entries.push_front(LineEntry::new(start)) {
            self.end_offset = popped.start_offset;
            true
        } else {
            false
        }
    }

    fn to_rel(&self, index: CacheIndex) -> Option<LineIndex> {
        match index {
            Rel(index) => Some(index),
            Abs(index) => {
                self.first_index
                    .filter(|&first| index >= first)
                    .map(|first| index - first)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    
}
