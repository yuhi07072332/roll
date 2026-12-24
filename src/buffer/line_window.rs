use std:: {
    collections::VecDeque,
    range::Range,
    cmp,
    ops::Index,
};

pub type LineIndex = usize;

/// A sliding window of line offsets.
#[derive(Debug)]
pub(super) struct LineWindow {
    first_line: LineIndex,
    offsets: VecDeque<usize>,
    max_index: usize,
}

pub(super) struct Requirement {
    pub(super) front: Option<LineIndex>,
    pub(super) back: Option<LineIndex>
}

impl LineWindow {
    /// Maximum offsets this window can store.
    const WINDOW_SIZE_MAX: usize = 512;

    pub fn new() -> Self {
        let mut offsets = VecDeque::with_capacity(Self::WINDOW_SIZE_MAX + 1);
        offsets.push_back(0);
        Self {
            first_line: 0,
            offsets,
            max_index: 0,
        }
    }
    
    pub fn range(&self) -> Range<LineIndex> {
        Range::from(self.first_line..self.first_line + self.offsets.len())
    }

    pub fn max_index(&self) -> LineIndex {
        self.max_index
    }

    pub fn first_index(&self) -> LineIndex {
        self.first_line
    }

    pub fn last_index(&self) -> LineIndex {
        self.first_line + self.offsets.len() - 1
    }

    pub fn offsets_at(&self, index: LineIndex) -> (usize, usize) {
        (self.offsets[index], self.offsets[index + 1])
    }


    pub fn requirement(&self, new_range: Range<LineIndex>) -> Requirement {
        debug_assert!(new_range.start <= new_range.end);

        let Range{start, end} = self.range();
        let Range{start: new_start, end: new_end} = new_range;

        // If the size of the `new_range` is bigger than `WINDOW_SIZE_MAX`, clamp `back`.
        let new_end = cmp::min(new_end, new_start.saturating_add(Self::WINDOW_SIZE_MAX));

        Requirement {
            front: (new_start < start).then_some(new_start),
            back: (end < new_end).then_some(new_end.saturating_sub(1)),
        }
    }

    pub fn push_front(&mut self, offset: usize) {
        self.max_index = cmp::max(self.max_index, offset);
        if self.offsets.len() == Self::WINDOW_SIZE_MAX {
            self.offsets.pop_back();
        }
        self.offsets.push_front(offset);
        self.first_line -= 1;
    }

    pub fn push_back(&mut self, offset: usize) {
        self.max_index = cmp::max(self.max_index, offset);
        if self.offsets.len() == Self::WINDOW_SIZE_MAX {
            self.offsets.pop_front();
            self.first_line += 1;
        }
        self.offsets.push_back(offset);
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
    
}
