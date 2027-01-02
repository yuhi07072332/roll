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

use crate::util::{Direction, LineIndex};

use anyhow::ensure;

pub const BYTES_PER_READ: usize = 512;

mod block;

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

    pub fn len(&self) -> usize { self.len }

    pub fn source_name(&self) -> &str {
        match &self.source {
            Source::File { name, .. } => name,
            Source::Stdin { .. } => "(stdin)",
        }
    }

    /// ```text
    ///  n = 4
    ///  |--0--|--1--|--2--|--3--|--4--|
    ///     ^offset
    ///  ^~~~~~~~~~~~~~~~~~~~~~~~^ returns
    /// ```
    pub fn require_next_lines_inclusive<'a> (&'a mut self, offset: usize, mut n: usize)
        -> io::Result<Lines<'a>> {
        self.line_offsets.clear();

        let mut offset = self.line_start(offset)?;
        self.line_offsets.push_back(offset);

        while n > 0
            && let Some(next) = self.next_line_start(offset)?
        {
            self.line_offsets.push_back(next);
            offset = next;
            n -= 1;
        }

        Ok(Lines::new(self))
    }

    /// ```text
    ///  n = 4
    ///  |--0--|--1--|--2--|--3--|--4--|
    ///                             ^offset
    ///  ^~~~~~~~~~~~~~~~~~~~~~~~^ returns
    /// ```
    pub fn require_prev_lines<'a> (&'a mut self, offset: usize, mut n: usize)
        -> io::Result<Lines<'a>> {
        self.line_offsets.clear();

        let mut offset = self.line_start(offset)?;
        self.line_offsets.push_back(offset);
        while n > 0
            && let Some(prev) = self.prev_line_start(offset)?
        {
            self.line_offsets.push_back(prev);
            offset = prev;
            n -= 1;
        }

        Ok(Lines::new(self))
    }

    /// ```text
    ///  n = 4
    ///  |--0--|--1--|--2--|--3--|--4--|
    ///     ^offset        ^~~~~~^ returns
    /// ```
    pub fn next_nth_line_offset_inclusive(&mut self, offset: usize, n: usize) 
        -> io::Result<Option<Range<usize>>> {
        let offset = self.line_start(offset)?;
        let (mut start, mut end) = (offset, offset);

        for _ in 0..n {
            match self.next_line_start(end)? {
                None => break,
                Some(next) => {
                    start = end;
                    end = next;
                }
            }
        }

        Ok((start != end).then_some(Range::from(start..end)))
    }

    /// ```text
    ///  n = 4
    ///  |--0--|--1--|--2--|--3--|--4--|
    ///  ^~~~~~^ returns             ^offset
    /// ```
    pub fn prev_nth_line_offset(&mut self, offset: usize, n: usize)
        -> io::Result<Option<Range<usize>>> {
        let offset = self.line_start(offset)?;
        let (mut start, mut end) = (offset, offset);

        for _ in 0..n + 1 {
            match self.prev_line_start(start)? {
                None => break,
                Some(prev) => {
                    end = start;
                    start = prev;
                }
            }
        }

        Ok((start != end).then_some(Range::from(start..end)))
    }

    pub fn on_buffer_read(&mut self, n: usize, bytes: Box<[u8]>) {
        let Source::Stdin { .. } = &self.source else {
            return;
        };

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
        }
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

fn line_from_chunks<'a>(mut chunks: Chunks<'a>) -> Option<Cow<'a, [u8]>> {
    let mut line = Cow::<_>::from(strip_line_end(chunks.next()?));

    for chunk in chunks {
        line.to_mut().extend_from_slice(strip_line_end(chunk))
    }

    Some(line)
}

pub type Line<'a> = (Range<usize>, Cow<'a, [u8]>);

#[derive(Debug)]
pub struct Lines<'a> {
    buffer: &'a Buffer,
    current: usize,
    current_back: usize,
}

impl<'a> Lines<'a> {
    fn new(buffer: &'a Buffer) -> Self {
        Self {
            buffer,
            current: 0,
            current_back: buffer.line_offsets.len()
        }
    }

    pub fn first_offset(&self) -> usize {
        *self.buffer.line_offsets.front().unwrap()
    }

    pub fn last_offset(&self) -> usize {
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
        let text = line_from_chunks(self.buffer.cache.chunks(start, end)?)?;

        self.current += 1;

        Some(((Range::from(start..end)), text))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.buffer.line_offsets.len();
        (len, Some(len))
    }
}

impl<'a> DoubleEndedIterator for Lines<'a> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let line_offsets = &self.buffer.line_offsets;

        if self.current_back == 0 {
            return None;
        }

        let (start, end) =
            (line_offsets[self.current_back - 1], line_offsets[self.current_back]);
        let text = line_from_chunks(self.buffer.cache.chunks(start, end)?)?;

        self.current_back -= 1;

        Some((Range::from(start..end), text))
    }
}

impl ExactSizeIterator for Lines<'_> {}

/*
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
*/
