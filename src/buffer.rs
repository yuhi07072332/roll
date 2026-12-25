#![allow(dead_code)]

use std::{
    borrow::Cow,
    fs::File,
    io::{ self, Seek, SeekFrom },
    path::Path,
    range::Range,
    cmp,
};

use block::{Block, BlockCache, BlockIndex::{self, *}};
use line_window::{LineWindow, Requirement};

pub use line_window::LineIndex;

pub const BYTES_PER_READ: usize = 512;

mod block;
mod line_window;

#[derive(Debug)]
enum Source {
    File{
        f: File,
        name: String,
    },
    Stdin {
        eof: bool,
    }
}

#[derive(Debug)]
pub struct Buffer {
    cache: BlockCache,
    source: Source,
    len: usize,
    line_window: LineWindow,
}

impl Buffer {
    pub fn from_file(path: &Path) -> io::Result<Self> {
        let mut f = File::open(path)?;
        let mut cache = BlockCache::default();

        let bytes_to_append = cache.capacity_bytes().unwrap();
        cache.append_from(&mut f, bytes_to_append)?;

        let len = f.metadata()?.len() as usize;
        let file_name = path.file_name().unwrap();

        Ok(Self::new(
            cache,
            Source::File{
                f,
                name: file_name.to_string_lossy().into()
            },
            len
        ))
    }

    pub fn from_stdin() -> Self {
        Self::new(BlockCache::with_no_limit(), Source::Stdin {eof: false}, 0)
    }

    pub fn source_name(&self) -> &str {
        match &self.source {
            Source::File { name, ..} => name,
            Source::Stdin { .. } => "(stdin)"
        }
    }

    pub fn line_count(&self) -> usize {
        self.line_window.max_index()
    }

    pub fn line_number_width(&self) -> u32 {
        self.line_window.max_index().checked_ilog10().unwrap_or(0) + 1
    }

    pub fn require_lines<'a>(&'a mut self, range: Range<LineIndex>) 
        -> io::Result<Lines<'a>> {
        let Requirement { front, back } = self.line_window.requirement(range);

        println!("requirement: {front:?}, {back:?}");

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

        println!("{:?}", self.line_window);
        println!("range: {:?}, {first_line}, {last_line}", self.line_window.range());
        let (start, end) = (
            self.line_window[first_line],
            self.line_window[last_line]
        );

        self.require_blocks(start, end)?;
        Ok(Lines::new(self, first_line, last_line).unwrap())
    }

    pub fn on_buffer_read(&mut self, n: usize, bytes: Box<[u8]>) {
        let Source::Stdin { .. } = &self.source else {
            return;
        };

        // Remove line_window sentinel, if has.
        if !self.line_window.is_empty()
            && let Some(block) = self.cache.last() 
            && block[block.len() - 1] != b'\n' {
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
            line_window: LineWindow::new()
        }
    }

    fn find_line_offset(&mut self, line: LineIndex) -> io::Result<()> {
        if line < self.line_window.first_index() {
            while line < self.line_window.first_index() {
                match self.prev_line_start()? {
                    Some(prev) => self.line_window.push_front(prev),
                    None => break
                }
            }
        } else if line > self.line_window.last_index() {
            while line > self.line_window.last_index() {
                println!("{line}, {}", self.line_window.last_index());
                match self.next_line_start()? {
                    Some(next) => self.line_window.push_back(next),
                    None => break
                }
            }
        }

        Ok(())
    }

    fn prev_line_start(&mut self) 
    -> io::Result<Option<usize>> {
        let line = self.line_window.first_index();
        if line == 0 {
            return Ok(None);
        }

        let mut end = self.line_window[line]
            .saturating_sub(1);

        while end > 0 {
            let block = self.require_block(Offset(end - 1))?;
            let local_off = end - block.offset();

            if let Some(i) = block
                .data()[..local_off]
                .iter()
                .rposition(|b| *b == b'\n') {
                return Ok(Some(block.offset() + i + 1))
            }

            end = block.offset();
        }

        Ok(Some(0))
    }

    fn next_line_start(&mut self)
    -> io::Result<Option<usize>> {
        let line_window = &self.line_window;
        let mut offset = line_window.last_offset();
        if offset == self.len {
            return Ok(None)
        }

        while offset < self.len {
            let block = self.require_block(Offset(offset))?;
            let local_off = offset - block.offset();

            if let Some(i) = block
                .data()[local_off..]
                .iter()
                .position(|b| *b == b'\n') {
                return Ok(Some(offset + i + 1))
            }

            offset = block.offset() + block.len();
        }

        Ok(Some(self.len))
    }

    fn require_block(&mut self, index: BlockIndex) -> io::Result<&Block> {
        let Source::File{f, ..} = &mut self.source else {
            return Ok(self.cache.try_get(index).unwrap())
        };

        if self.cache.contains(index) {
            return Ok(self.cache.try_get(index).unwrap())
        }

        let block = self.cache.put(index);
        f.seek(SeekFrom::Start(block.offset() as u64))?;
        block.write_from( f)?;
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

#[derive(Debug)]
pub struct Line<'a>(pub LineIndex, pub Cow<'a, [u8]>);

pub struct Lines<'a> {
    buffer: &'a Buffer,
    current: LineIndex,
    current_back: LineIndex,
    start: LineIndex,
    end: LineIndex,
}

impl<'a> Lines<'a> {
    fn new(buffer: &'a Buffer, start: LineIndex, end: LineIndex) 
        -> Option<Self> {
        Some(Self {
            buffer,
            current: start,
            current_back: end,
            start,
            end,
        })
    }
}

impl<'a> Iterator for Lines<'a> {
    type Item = Line<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.current == self.end {
            return None;
        }

        let line_window = &self.buffer.line_window;
        let (start, end) = line_window.offsets_at(self.current).unwrap();

        let mut chunks = self.buffer.cache.chunks(start, end)?;
        let mut line = Cow::<_>::from(strip_line_end(chunks.next()?));

        for chunk in chunks {
            line.to_mut().extend_from_slice(strip_line_end(chunk))
        }

        let line_index = self.current;
        self.current += 1;
        Some(Line(line_index, line))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.end - self.start;
        (len, Some(len))
    }
}

impl <'a> DoubleEndedIterator for Lines<'a> {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.current_back == self.start {
            return None;
        }

        let line_index = self.current_back;
        self.current_back -= 1;

        let line_window = &self.buffer.line_window;
        let (start, end) = line_window.offsets_at(self.current_back).unwrap();

        let mut chunks = self.buffer.cache.chunks(start, end)?;
        println!("b{} -> {}, {:?}", start, end, chunks);
        let mut line = Cow::<_>::from(strip_line_end(chunks.next()?));

        for chunk in chunks {
            line.to_mut().extend_from_slice(strip_line_end(chunk))
        }

        println!("bstripped: {}", line.escape_ascii());
        Some(Line(line_index, line))
    }
}

impl ExactSizeIterator for Lines<'_> {}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::{*, block::BLOCK_SIZE};

    impl Buffer {
        fn test() -> Self {
            Self::new(BlockCache::with_capacity(3), Source::Stdin{ eof: true }, 0)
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
    fn buffer_find_lines_from_beginning() -> io::Result<()> {
        let mut buf = Buffer::test();

        let s1 = b"first line\nsecond line\r\nthird line";
        buf.append(s1);

        let mut lines = buf.require_lines(Range::from(0..3))?;
        assert_eq!(lines.len(), 3);
        assert_eq!(lines.next().unwrap().1.as_ref(), b"first line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"second line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"third line");
        assert_matches!(lines.next(), None);

        let s2 = b" continue\r\n";
        buf.append(s2);

        let mut lines = buf.require_lines(Range::from(0..10))?;
        assert_eq!(lines.len(), 3);
        assert_eq!(lines.next().unwrap().1.as_ref(), b"first line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"second line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"third line continue");
        assert_matches!(lines.next(), None);

        let s3 = b"fourth line\n";
        buf.append(s3);
        let mut lines = buf.require_lines(Range::from(0..10))?;
        assert_eq!(lines.len(), 4);
        assert_eq!(lines.next().unwrap().1.as_ref(), b"first line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"second line");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"third line continue");
        assert_eq!(lines.next().unwrap().1.as_ref(), b"fourth line");
        assert_matches!(lines.next(), None);

        assert_eq!(lines.next_back().unwrap().1.as_ref(), b"fourth line");
        assert_eq!(lines.next_back().unwrap().1.as_ref(), b"third line continue");
        assert_eq!(lines.next_back().unwrap().1.as_ref(), b"second line");
        assert_eq!(lines.next_back().unwrap().1.as_ref(), b"first line");
        assert_matches!(lines.next_back(), None);

        let mut lines = buf.require_lines(Range::from(1..4))?;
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
        let mut lines = buf.require_lines(Range::from(0..10))?;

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
    fn buffer_find_front_lines() -> io::Result<()> {
        let mut buf = Buffer::test();
        buf.append(&b"aaaaaaaaaaaaaaa\n".repeat(1024));

        let lines = buf.require_lines(Range::from(512..1024))?;
        assert_eq!(lines.len(), 512);
        assert_eq!(buf.line_window.first_index(), 512);

        let lines = buf.require_lines(Range::from(512..1030))?;
        assert_eq!(lines.len(), 512);
        assert_eq!(buf.line_window.first_index(), 512);

        let mut lines = buf.require_lines(Range::from(0..1025))?;
        assert_eq!(lines.len(), 512);

        for _ in 0..512 {
            assert_eq!(lines.next().unwrap().1.as_ref(), b"aaaaaaaaaaaaaaa");
        }

        assert_eq!(buf.line_window.first_index(), 0);
        Ok(())
    }

    #[test]
    fn line_across_blocks() -> io::Result<()> {
        let s = b"lorem ipsum dolor sit";
        let begin = BLOCK_SIZE - 10;

        let mut buf = Buffer::test();
        buf.append(&b"a".repeat(begin));
        buf.append(b"\n");
        buf.append(s);

        let block = buf.cache.try_get_untouched(Id(0)).unwrap();
        assert_eq!(&block.data()[begin + 1..], &s[..9]);

        println!("{:?}", buf.line_window);
        let mut lines = buf.require_lines(Range::from(1..2))?;
        assert_eq!(lines.next().unwrap().1.as_ref(), s);

        Ok(())
    }

}
