use std::{cmp, collections::VecDeque, ops::Index, range::Range};

use crate::util::LineIndex;

/// A sliding window of line offsets.
#[derive(Debug)]
pub(super) struct LineWindow {
    first_line: LineIndex,
    offsets: VecDeque<usize>,
    max_index: usize,
}

pub(super) struct Requirement {
    pub(super) front: Option<LineIndex>,
    pub(super) back: Option<LineIndex>,
}

impl LineWindow {
    /// Maximum offsets this window can store.
    const WINDOW_SIZE_MAX: usize = 513;

    pub fn new() -> Self {
        let mut offsets = VecDeque::with_capacity(Self::WINDOW_SIZE_MAX);
        offsets.push_back(0);
        Self {
            first_line: 0,
            offsets,
            max_index: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.offsets.len() < 2
    }

    pub fn offset_at(&self, index: LineIndex) -> Option<usize> {
        self.range().contains(&index).then_some(self[index])
    }

    /// Returns the highest line index ever pushed into the window,
    /// regardless of whether it is still cached.
    pub fn max_index(&self) -> LineIndex {
        self.max_index
    }

    pub fn first_index(&self) -> LineIndex {
        self.first_line
    }

    pub fn last_index(&self) -> LineIndex {
        self.first_line + self.offsets.len() - 1
    }

    pub fn first_offset(&self) -> usize {
        self[self.first_index()]
    }

    pub fn last_offset(&self) -> usize {
        self[self.last_index()]
    }

    pub fn range(&self) -> Range<LineIndex> {
        Range::from(self.first_index()..self.last_index() + 1)
    }

    pub fn offsets_at(&self, index: LineIndex) -> Option<(usize, usize)> {
        (index < self.last_index()).then_some((self[index], self[index + 1]))
    }

    pub fn requirement(&self, new_range: Range<LineIndex>) -> Requirement {
        debug_assert!(new_range.start <= new_range.end);

        let Range { start, end } = self.range();
        let Range {
            start: new_start,
            end: new_end,
        } = new_range;

        // If the size of the `new_range` is bigger than `WINDOW_SIZE_MAX - 1`, clamp `new_end`.
        let new_end = cmp::min(
            new_end,
            new_start.saturating_add(Self::WINDOW_SIZE_MAX - 1),
        );
        Requirement {
            front: (new_start < start).then_some(new_start),
            back: (end < new_end).then_some(new_end),
        }
    }

    pub fn push_front(&mut self, offset: usize) {
        if self.offsets.len() == Self::WINDOW_SIZE_MAX {
            self.offsets.pop_back();
        }
        self.offsets.push_front(offset);
        self.first_line -= 1;
    }

    pub fn push_back(&mut self, offset: usize) {
        if self.offsets.len() == Self::WINDOW_SIZE_MAX {
            self.offsets.pop_front();
            self.first_line += 1;
        }
        self.offsets.push_back(offset);
        self.max_index = cmp::max(self.max_index, self.last_index());
    }

    pub fn pop_back(&mut self) {
        self.offsets.pop_back();
    }
}

impl Index<LineIndex> for LineWindow {
    type Output = usize;

    fn index(&self, index: LineIndex) -> &Self::Output {
        &self.offsets[index - self.first_line]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_window_scroll() {
        let mut lw = LineWindow::new();
        for i in 1..LineWindow::WINDOW_SIZE_MAX {
            lw.push_back(i);
        }
        println!("{:?}", lw);
        assert_eq!(lw.first_index(), 0);
        assert_eq!(lw.last_index(), LineWindow::WINDOW_SIZE_MAX - 1);
        assert_eq!(lw.first_offset(), 0);

        lw.push_back(LineWindow::WINDOW_SIZE_MAX);
        println!("{:?}", lw);
        assert_eq!(lw.first_index(), 1);
        assert_eq!(lw.first_offset(), 1);
        assert_eq!(lw.last_offset(), LineWindow::WINDOW_SIZE_MAX);

        lw.push_back(LineWindow::WINDOW_SIZE_MAX + 1);
        println!("{:?}", lw);
        assert_eq!(lw.first_index(), 2);
        assert_eq!(lw.first_offset(), 2);
        assert_eq!(lw.last_offset(), LineWindow::WINDOW_SIZE_MAX + 1);

        lw.push_front(1);
        lw.push_front(0);
        println!("{:?}", lw);
        assert_eq!(lw.first_index(), 0);
        assert_eq!(lw.first_offset(), 0);
        assert_eq!(lw.last_offset(), LineWindow::WINDOW_SIZE_MAX - 1);
    }
}
