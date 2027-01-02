use std::{
    collections::VecDeque, ops::Deref, range::Range
};

pub type LineIndex = usize;

#[derive(Debug, Clone, Copy)]
pub enum Direction {
    Forward,
    Backward,
}

#[derive(Debug)]
pub struct BoundedDeque<T> {
    deque: VecDeque<T>,
    cap: usize
}

impl<T> BoundedDeque<T> {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            deque: VecDeque::with_capacity(cap),
            cap
        }
    }

    pub fn pop_front(&mut self) -> Option<T> {
        self.deque.pop_front()
    }

    pub fn pop_back(&mut self) -> Option<T> {
        self.deque.pop_back()
    }

    pub fn push_front(&mut self, value: T) -> Option<T> {
        let popped = if self.deque.len() == self.cap {
            self.deque.pop_back()
        } else {
            None
        };
        self.deque.push_front(value);
        popped
    }

    pub fn push_back(&mut self, value: T) -> Option<T> {
        let popped = if self.deque.len() == self.cap {
            self.deque.pop_front()
        } else {
            None
        };
        self.deque.push_back(value);
        popped
    }

    pub fn clear(&mut self) {
        self.deque.clear();
    }
}

impl<T> Deref for BoundedDeque<T> {
    type Target = VecDeque<T>;

    fn deref(&self) -> &Self::Target { &self.deque }
}

#[cfg(test)]
mod tests {
    use std::{ops::Range, assert_matches};
    use super::*;

    #[test]
    fn bouded_deque() {
        let mut bd = BoundedDeque::<i32>::with_capacity(5);
        for i in 0..4 {
            bd.push_back(i);
        }

        fn check_items(bd: &BoundedDeque<i32>, items: Range<i32>) {
            println!("current: {:?}", bd);

            for (v, item) in bd.iter().zip(items) {
                assert_eq!(*v, item)
            }
        }

        check_items(&bd, 0..4);

        assert_matches!(bd.push_back(4), None);
        check_items(&bd, 0..5);

        assert_matches!(bd.push_back(5), Some(0));
        check_items(&bd, 1..6);

        assert_matches!(bd.pop_back(), Some(5));
        check_items(&bd, 1..5);

        assert_matches!(bd.push_front(0), None);
        check_items(&bd, 0..5);

        assert_matches!(bd.push_front(-1), Some(4));
        check_items(&bd, -1..4);

        assert_matches!(bd.push_back(4), Some(-1));
        check_items(&bd, 0..4);
    }
}
