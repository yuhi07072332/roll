use std::range::Range;

pub trait RangeExt<Idx> {
    fn overlaps_left(&self, rhs: &Range<Idx>) -> bool;
    fn overlaps_right(&self, rhs: &Range<Idx>) -> bool;
    fn contains_range(&self, rhs: &Range<Idx>) -> bool;
    fn len(&self) -> Idx;
}

impl RangeExt<usize> for Range<usize> {
    fn overlaps_left(&self, rhs: &Range<usize>) -> bool {
        !self.is_empty()
            && !rhs.is_empty()
            && self.start >= rhs.start
            && self.start < rhs.end
            && self.end > rhs.end
    }

    fn overlaps_right(&self, rhs: &Range<usize>) -> bool {
        !self.is_empty()
            && !rhs.is_empty()
            && self.end > rhs.start
            && self.end <= rhs.end
            && self.start < rhs.start
    }

    fn contains_range(&self, rhs: &Range<usize>) -> bool {
        !self.is_empty()
            && !rhs.is_empty()
            && self.start <= rhs.start
            && self.end >= rhs.end
    }

    fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }
}
