use std::{cmp, ops::Index, range::Range};

use crate::{search::Direction, util::{BoundedDeque, LineIndex}};

use super::render::DisplayLine;

struct LineEntry {
    offset: usize,
    rendered: Option<DisplayLine>
}

/// A sliding window of line offsets.
#[derive(Debug)]
pub(super) struct LineWindow {
    front_index: Option<LineIndex>,
    offsets: BoundedDeque<usize>,
}

pub(super) enum JumpRequirement {
    /// [`push_back`] from the start
    FromStart,

    /// How many lines to [`push_front`] or [`push_back`]
    Push {
        front: usize,
        back: usize,
    },
}


impl LineWindow {
    /// Maximum offsets this window can store.
    const WINDOW_SIZE_MAX: usize = 513;

    pub fn new() -> Self {
        let mut offsets = BoundedDeque::with_capacity(Self::WINDOW_SIZE_MAX);
        offsets.push_back(0);
        Self {
            front_index: Some(0),
            offsets,
        }
    }

    pub fn is_empty(&self) -> bool { self.offsets.is_empty() }
    pub fn offsets(&self) -> &BoundedDeque<usize> { &self.offsets }
    pub fn cursor_offset(&self) -> usize { self.offsets[self.cursor] }
    pub fn front_index(&self) -> Option<LineIndex> { self.front_index }
    pub fn back_index(&self) -> Option<LineIndex> { 
        if self.is_empty() {
            return None
        }
        self.front_index.map(|i| i + self.offsets.len() - 1)
    }

    pub fn offset_range(&self) -> Range<usize> {
        Range::from(self.offsets[0]..*self.offsets.back().unwrap())
    }

    pub fn offset_at(&self, index: LineIndex) -> Option<usize> {
        let local_index = index.checked_sub(self.front_index()?)?;
        self.offsets.get(local_index).copied()
    }

    pub fn scroll_requirement(&self, nlines: usize, direction: Direction) {
        
    }

    pub fn jump_requirement(&self, new_range: Range<LineIndex>) -> JumpRequirement {
        debug_assert!(new_range.start <= new_range.end);

        let (Some(front), Some(back)) = 
            (self.front_index(), self.back_index()) else {
            return JumpRequirement::FromStart;
        };

        let Range {
            start: new_start,
            end: new_end,
        } = new_range;

        // If the size of the `new_range` is bigger than `WINDOW_SIZE_MAX - 1`, clamp `new_end`.
        let new_end = cmp::min(
            new_end,
            new_start.saturating_add(Self::WINDOW_SIZE_MAX - 1),
        );

        // TODO: Push Optimize

        JumpRequirement::Push {
            front: front.saturating_sub(new_start),
            back: new_end.saturating_sub(back)
        }
    }

    pub fn push_back(&mut self, offset: usize) {
        if self.offsets.push_back(offset).is_some() {
            if let Some(first) = &mut self.front_index {
                *first += 1;
            }
            self.cursor = self.cursor.saturating_sub(1);
        }
    }

    pub fn push_front(&mut self, offset: usize) {
        self.offsets.push_front(offset);
        if let Some(first) = &mut self.front_index {
            *first -= 1;
        }
    }

    pub fn pop_back(&mut self) {
        if self.offsets.len() > 1 {
            self.offsets.pop_back();
        }
    }

    pub fn from_start(&mut self) {
        self.offsets.clear();
        self.offsets.push_back(0);
        self.front_index = Some(0);
        self.cursor = 0;
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_requirement() {
        // TODO:
    }
}
