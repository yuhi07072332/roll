#![allow(dead_code)]

use std::{
    borrow::Cow,
    cmp,
    collections::VecDeque,
    fs::File,
    io::{self, Seek, SeekFrom},
    path::Path,
    range::Range,
};

use block::{
    Block, BlockCache,
    BlockIndex::{self, *},
    Chunks,
};
use line_window::{LineWindow, Requirement};

use crate::util::{Direction, LineIndex};

use anyhow::ensure;

pub const BYTES_PER_READ: usize = 512;

mod block;
mod line_window;

#[derive(Debug)]
enum Source {
    File { f: File, name: String },
    Stdin { eof: bool },
}

#[derive(Debug)]
pub struct Buffer {
    cache: BlockCache,
    source: Source,
    len: usize,

    /// Temporary line offsets for [`Lines`].
    line_offsets: VecDeque<usize>,

    /// A sliding cache of line offsets for [`IndexedLines`].
    line_window: LineWindow,
}

impl Buffer {
    pub fn from_file(path: &Path) -> anyhow::Result<Self> {
        ensure!(path.is_file(), "{} is not a file", path.to_string_lossy());

        let mut f = File::open(path)?;
        let mut cache = BlockCache::default();

        let bytes_to_append = cache.capacity_bytes().unwrap();
        cache.append_from(&mut f, bytes_to_append)?;

        let len = f.metadata()?.len() as usize;
        let file_name = path.file_name().unwrap();

        Ok(Self::new(
            cache,
            Source::File {
                f,
                name: file_name.to_string_lossy().into(),
            },
            len,
        ))
    }

    pub fn from_stdin() -> Self {
        Self::new(BlockCache::with_no_limit(), Source::Stdin { eof: false }, 0)
    }

    pub fn source_name(&self) -> &str {
        match &self.source {
            Source::File { name, .. } => name,
            Source::Stdin { .. } => "(stdin)",
        }
    }

    pub fn line_count(&self) -> usize {
        self.line_window.max_index().saturating_sub(1)
    }

    /// Returns up to `nlines` consecutive lines starting with the line
    /// containing the offset `from`.
    fn require_lines<'a>(
        &'a mut self,
        from: usize,
        mut nlines: usize,
        direction: Direction,
    ) -> io::Result<Lines<'a>> {
        self.line_offsets.clear();

        let mut current = match direction {
            Direction::Forward => {
                let start = self.line_start(from)?;
                self.line_offsets.push_back(start);
                start
            }
            Direction::Backward => {
                let end = self.next_line_start(from)?.unwrap_or(self.len);
                let start = self.line_start(from)?;
                self.line_offsets.push_front(end);
                self.line_offsets.push_front(start);
                nlines -= 1;
                start
            }
        };

        match direction {
            Direction::Forward => {
                while nlines > 0
                    && let Some(next) = self.next_line_start(current)?
                {
                    self.line_offsets.push_back(next);
                    current = next;
                    nlines -= 1;
                }
            }
            Direction::Backward => {
                while nlines > 0
                    && let Some(prev) = self.prev_line_start(current)?
                {
                    self.line_offsets.push_front(prev);
                    current = prev;
                    nlines -= 1;
                }
            }
        }

        Ok(Lines::new(self))
    }

    pub fn require_indexed_lines<'a>(
        &'a mut self,
        range: Range<LineIndex>,
    ) -> io::Result<IndexedLines<'a>> {
        let Requirement { front, back } = self.line_window.requirement(range);

        let first_line = if let Some(front) = front {
            self.find_line_offset(front)?;
            self.line_window.first_index()
        } else {
            cmp::max(range.start, self.line_window.first_index())
        };

        let last_line = if let Some(back) = back {
            self.find_line_offset(back)?;
            self.line_window.last_index()
        } else {
            cmp::min(range.end, self.line_window.last_index())
        };

        let (start_off, end_off) =
            (self.line_window[first_line], self.line_window[last_line]);

        self.require_blocks(start_off, end_off)?;
        Ok(IndexedLines::new(self, first_line, last_line))
    }

    pub fn on_buffer_read(&mut self, n: usize, bytes: Box<[u8]>) {
        let Source::Stdin { .. } = &self.source else {
            return;
        };

        // Remove line_window sentinel, if has.
        if !self.line_window.is_empty()
            && let Some(block) = self.cache.last()
            && block[block.len() - 1] != b'\n'
        {
            self.line_window.pop_back();
        }

        let bytes = &bytes.as_ref()[..n];
        self.cache.append(bytes);

        self.len += n;
    }

    pub fn on_buffer_eof(&mut self) {
        if let Source::Stdin { eof } = &mut self.source {
            *eof = true;
        }
    }

    fn new(cache: BlockCache, source: Source, len: usize) -> Self {
        Self {
            cache,
            source,
            len,
            line_offsets: VecDeque::new(),
            line_window: LineWindow::new(),
        }
    }

    fn find_line_offset(&mut self, line: LineIndex) -> io::Result<()> {
        while line < self.line_window.first_index() {
            match self.prev_line_start(self.line_window.first_offset())? {
                Some(prev) => self.line_window.push_front(prev),
                None => break,
            }
        }
        while line > self.line_window.last_index() {
            match self.next_line_start(self.line_window.last_offset())? {
                Some(next) => self.line_window.push_back(next),
                None => break,
            }
        }

        Ok(())
    }

    fn line_start(&mut self, mut offset: usize) -> io::Result<usize> {
        while offset > 0 {
            let block = self.require_block(Offset(offset))?;
            let local_off = offset - block.offset();

            if let Some(i) =
                block.data()[..local_off].iter().rposition(|b| *b == b'\n')
            {
                return Ok(block.offset() + i + 1);
            }

            offset = block.offset().saturating_sub(1);
        }

        Ok(0)
    }

    fn prev_line_start(&mut self, offset: usize) -> io::Result<Option<usize>> {
        match self.line_start(offset)? {
            0 => Ok(None),
            n => Some(self.line_start(n - 1)).transpose(),
        }
    }

    fn next_line_start(
        &mut self,
        mut offset: usize,
    ) -> io::Result<Option<usize>> {
        if offset == self.len {
            return Ok(None);
        }

        while offset < self.len {
            let block = self.require_block(Offset(offset))?;
            let local_off = offset - block.offset();

            if let Some(i) =
                block.data()[local_off..].iter().position(|b| *b == b'\n')
            {
                return Ok(Some(offset + i + 1));
            }

            offset = block.offset() + block.len();
        }

        Ok(Some(self.len))
    }

    fn require_block(&mut self, index: BlockIndex) -> io::Result<&Block> {
        let Source::File { f, .. } = &mut self.source else {
            return Ok(self.cache.try_get(index).unwrap());
        };

        if self.cache.contains(index) {
            return Ok(self.cache.try_get(index).unwrap());
        }

        let block = self.cache.put(index);
        f.seek(SeekFrom::Start(block.offset() as u64))?;
        block.write_from(f)?;
        Ok(block)
    }

    fn require_blocks(&mut self, start: usize, end: usize) -> io::Result<()> {
        let mut offset = start;

        while offset < end {
            let block = self.require_block(Offset(offset))?;
            offset += block.len();
        }

        Ok(())
    }
}

fn strip_line_end(bytes: &[u8]) -> &[u8] {
    match bytes {
        [rest @ .., b'\r', b'\n'] => rest,
        [rest @ .., b'\n'] => rest,
        _ => bytes,
    }
}

fn line_from_chunks<'a>(mut chunks: Chunks<'a>) -> Option<Line<'a>> {
    let mut line = Cow::<_>::from(strip_line_end(chunks.next()?));

    for chunk in chunks {
        line.to_mut().extend_from_slice(strip_line_end(chunk))
    }

    Some(line)
}

pub type Line<'a> = Cow<'a, [u8]>;

#[derive(Debug)]
pub struct Lines<'a> {
    buffer: &'a Buffer,
    current: usize,
}

impl<'a> Lines<'a> {
    fn new(buffer: &'a Buffer) -> Self { Self { buffer, current: 0 } }

    pub fn start_offset(&self) -> usize {
        *self.buffer.line_offsets.front().unwrap()
    }

    pub fn end_offset(&self) -> usize {
        *self.buffer.line_offsets.back().unwrap()
    }
}

impl<'a> Iterator for Lines<'a> {
    type Item = Line<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let line_offsets = &self.buffer.line_offsets;

        if self.current == line_offsets.len() - 1 {
            return None;
        }

        let (start, end) =
            (line_offsets[self.current], line_offsets[self.current + 1]);
        let line = line_from_chunks(self.buffer.cache.chunks(start, end)?)?;

        self.current += 1;

        Some(line)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.buffer.line_offsets.len();
        (len, Some(len))
    }
}

impl ExactSizeIterator for Lines<'_> {}

#[derive(Debug)]
pub struct IndexedLine<'a>(pub LineIndex, pub Line<'a>);

pub struct IndexedLines<'a> {
    buffer: &'a Buffer,
    current: LineIndex,
    current_back: LineIndex,
    start: LineIndex,
    end: LineIndex,
}

impl<'a> IndexedLines<'a> {
    fn new(buffer: &'a Buffer, start: LineIndex, end: LineIndex) -> Self {
        Self {
            buffer,
            current: start,
            current_back: end,
            start,
            end,
        }
    }
}

impl<'a> Iterator for IndexedLines<'a> {
    type Item = IndexedLine<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.current == self.end {
            return None;
        }

        let line_window = &self.buffer.line_window;
        let (start, end) = line_window.offsets_at(self.current).unwrap();
        let line = line_from_chunks(self.buffer.cache.chunks(start, end)?)?;

        let line_index = self.current;
        self.current += 1;
        Some(IndexedLine(line_index, line))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.end - self.start;
        (len, Some(len))
    }
}

impl<'a> DoubleEndedIterator for IndexedLines<'a> {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.current_back == self.start {
            return None;
        }

        let line_index = self.current_back;
        self.current_back -= 1;

        let line_window = &self.buffer.line_window;
        let (start, end) = line_window.offsets_at(self.current_back).unwrap();
        let line = line_from_chunks(self.buffer.cache.chunks(start, end)?)?;

        Some(IndexedLine(line_index, line))
    }
}

impl ExactSizeIterator for IndexedLines<'_> {}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::{block::BLOCK_SIZE, *};

    //TODO: Lines test

    impl Buffer {
        fn test() -> Self {
            Self::new(
                BlockCache::with_capacity(3),
                Source::Stdin { eof: true },
                0,
            )
        }

        fn append(&mut self, bytes: &[u8]) {
            self.on_buffer_read(bytes.len(), bytes.into());
        }
    }

    #[test]
    fn on_buffer_read() {
        let mut buf = Buffer::test();
        let s1 = b"first line\nsecond line\nthird line\n";
        buf.append(s1);

        assert_eq!(buf.len, s1.len());

        let s2 = b"fourth line";
        buf.append(s2);
        assert_eq!(buf.len, s1.len() + s2.len());
    }

    #[test]
    fn buffer_require_indexed_lines_from_beginning() -> io::Result<()> {
        let mut buf = Buffer::test();

        let s1 = b"first line\nsecond line\r\nthird line";
        buf.append(s1);

        let mut lines = buf.require_indexed_lines(Range::from(0..3))?;
        assert_eq!(lines.len(), 3);
        assert_eq!(lines.next().unwrap().1.as_ref(), b"first line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"second line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"third line");
        assert_matches!(lines.next(), None);

        let s2 = b" continue\r\n";
        buf.append(s2);

        let mut lines = buf.require_indexed_lines(Range::from(0..10))?;
        assert_eq!(lines.len(), 3);
        assert_eq!(lines.next().unwrap().1.as_ref(), b"first line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"second line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"third line continue");
        assert_matches!(lines.next(), None);

        let s3 = b"fourth line\n";
        buf.append(s3);
        let mut lines = buf.require_indexed_lines(Range::from(0..10))?;
        assert_eq!(lines.len(), 4);
        assert_eq!(lines.next().unwrap().1.as_ref(), b"first line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"second line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"third line continue");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"fourth line");
        assert_matches!(lines.next(), None);

        assert_eq!(lines.next_back().unwrap().1.as_ref(), b"fourth line");
        assert_eq!(
            lines.next_back().unwrap().1.as_ref(),
            b"third line continue"
        );
        assert_eq!(lines.next_back().unwrap().1.as_ref(), b"second line");
        assert_eq!(lines.next_back().unwrap().1.as_ref(), b"first line");
        assert_matches!(lines.next_back(), None);

        let mut lines = buf.require_indexed_lines(Range::from(1..4))?;
        assert_eq!(lines.len(), 3);
        assert_eq!(lines.next().unwrap().1.as_ref(), b"second line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"third line continue");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"fourth line");
        assert_matches!(lines.next(), None);

        Ok(())
    }

    #[test]
    fn buffer_empty_lines() -> io::Result<()> {
        let mut buf = Buffer::test();

        buf.append(b"\nlorem\n\nipsum\n\n\n");
        println!("{:?}", buf.line_window);
        let mut lines = buf.require_indexed_lines(Range::from(0..10))?;

        assert_eq!(lines.len(), 6);
        assert_eq!(lines.next().unwrap().1.as_ref(), b"");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"lorem");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"ipsum");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"");

        Ok(())
    }

    #[test]
    fn buffer_require_indexed_lines_backward() -> io::Result<()> {
        let mut buf = Buffer::test();
        buf.append(&b"aaaaaaaaaaaaaaa\n".repeat(1024));

        let lines = buf.require_indexed_lines(Range::from(512..1024))?;
        assert_eq!(lines.len(), 512);
        assert_eq!(buf.line_window.first_index(), 512);

        let lines = buf.require_indexed_lines(Range::from(512..1030))?;
        assert_eq!(lines.len(), 512);
        assert_eq!(buf.line_window.first_index(), 512);

        let mut lines = buf.require_indexed_lines(Range::from(0..1025))?;
        assert_eq!(lines.len(), 512);

        for _ in 0..512 {
            assert_eq!(lines.next().unwrap().1.as_ref(), b"aaaaaaaaaaaaaaa");
        }

        assert_eq!(buf.line_window.first_index(), 0);
        Ok(())
    }

    #[test]
    fn buffer_line_across_blocks() -> io::Result<()> {
        let s = b"lorem ipsum dolor sit";
        let begin = BLOCK_SIZE - 10;

        let mut buf = Buffer::test();
        buf.append(&b"a".repeat(begin));
        buf.append(b"\n");
        buf.append(s);

        let block = buf.cache.try_get_untouched(Id(0)).unwrap();
        assert_eq!(&block.data()[begin + 1..], &s[..9]);

        println!("{:?}", buf.line_window);
        let mut lines = buf.require_indexed_lines(Range::from(1..2))?;
        assert_eq!(lines.next().unwrap().1.as_ref(), s);

        Ok(())
    }

    #[test]
    fn buffer_require_lines_forward() -> io::Result<()> {
        let s = b"first line\nsecond line\r\nthird line";

        let mut buf = Buffer::test();
        buf.append(s);

        fn check_lines(mut lines: Lines<'_>) {
            assert_eq!(lines.next().unwrap().as_ref(), b"first line");
            assert_eq!(lines.next().unwrap().as_ref(), b"second line");
            assert_eq!(lines.next().unwrap().as_ref(), b"third line");
            assert_matches!(lines.next(), None);
        }

        check_lines(buf.require_lines(0, 3, Direction::Forward)?);
        check_lines(buf.require_lines(5, 3, Direction::Forward)?);
        check_lines(buf.require_lines(5, 10, Direction::Forward)?);
        check_lines(buf.require_lines(10, 10, Direction::Forward)?);

        let mut lines = buf.require_lines(13, 10, Direction::Forward)?;
        assert_eq!(lines.next().unwrap().as_ref(), b"second line");
        assert_eq!(lines.next().unwrap().as_ref(), b"third line");
        assert_matches!(lines.next(), None);

        let mut lines = buf.require_lines(25, 10, Direction::Forward)?;
        assert_eq!(lines.next().unwrap().as_ref(), b"third line");
        assert_matches!(lines.next(), None);

        Ok(())
    }

    #[test]
    fn buffer_require_lines_backward() -> io::Result<()> {
        let s = b"first line\nsecond line\r\nthird line";

        let mut buf = Buffer::test();
        buf.append(s);

        fn check_lines(mut lines: Lines<'_>) {
            println!("lines: {} -> {}", lines.start_offset(), lines.end_offset());
            assert_eq!(lines.next().unwrap().as_ref(), b"first line");
            assert_eq!(lines.next().unwrap().as_ref(), b"second line");
            assert_eq!(lines.next().unwrap().as_ref(), b"third line");
            assert_matches!(lines.next(), None);
        }

        check_lines(buf.require_lines(s.len(), 3, Direction::Backward)?);
        check_lines(buf.require_lines(s.len() - 5, 3, Direction::Backward)?);
        check_lines(buf.require_lines(s.len() - 5, 10, Direction::Backward)?);

        let mut lines = buf.require_lines(12, 10, Direction::Backward)?;
        assert_eq!(lines.next().unwrap().as_ref(), b"first line");
        assert_eq!(lines.next().unwrap().as_ref(), b"second line");
        assert_matches!(lines.next(), None);

        let mut lines = buf.require_lines(5, 10, Direction::Backward)?;
        assert_eq!(lines.next().unwrap().as_ref(), b"first line");
        assert_matches!(lines.next(), None);

        Ok(())
    }
}
