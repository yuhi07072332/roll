use std::{
    fs::File, io::{self, Read}, ops::Range, path::Path,
    cmp
};

use block::BlockCache;

pub type Line<'a> = (usize, &'a [u8]);

pub const BYTES_PER_READ: usize = 512;

mod block;

#[derive(Debug)]
enum Source {
    File(File),
    Stdin
}

#[derive(Debug)]
pub struct Buffer {
    data: BlockCache,
    source: Source,
    end_offset: usize,
    is_reading: bool,
}

impl Buffer {
    pub fn from_file(path: &Path) -> io::Result<Buffer> {
        let mut f = File::open(path)?;
        let mut data = BlockCache::new();

        let bytes_to_append = data.capacity_bytes().unwrap();

        data.append_from(&mut f, bytes_to_append)?;

        let end_offset = data
            .last()
            .map(|last| last.offset() + last.len())
            .unwrap_or(0);

        Ok(Buffer {
            data,
            source: Source::File(f),
            end_offset,
            is_reading: false,
        })
    }

    pub fn from_stdin() -> Buffer {
        Buffer {
            data: BlockCache::with_capacity(None),
            source: Source::Stdin,
            end_offset: 0,
            is_reading: true
        }
    }

    pub fn is_reading(&self) -> bool {
        self.is_reading
    }

    pub fn line_at(&self, index: usize) -> Option<&[u8]> {
        // let begin_idx = *self.line_starts.get(index)?;
        // let end_idx = *self.line_starts.get(index + 1)?;
        //
        // let mut line = &self.data[begin_idx..end_idx];
        // if let Some(last) = line.last()
        //     && *last == b'\n'
        // {
        //     line = &line[..line.len() - 1];
        //
        //     if let Some(last) = line.last()
        //         && *last == b'\r'
        //     {
        //         line = &line[..line.len() - 1];
        //     }
        // }
        //
        // Some(line)
        todo!();
    }

    pub fn on_buffer_read(&mut self, n: usize, bytes: Box<[u8]>) {
        self.append(&bytes.as_ref()[..n]);
    }

    pub fn on_buffer_eof(&mut self) {
        self.is_reading = false
    }

    pub fn lines_in<'a>(&'a self, range: Range<usize>) -> LinesIter<'a> {
        LinesIter { buf: self, range }
    }

    pub fn lines<'a>(&'a self, from: usize, take: usize) -> LinesIter<'a> {
        self.lines_in(from..from + take)
    }

    pub fn line_count(&self) -> usize {
        // self.line_starts.len().saturating_sub(1);
        todo!();
    }

    pub fn line_number_width(&self) -> u16 {
        (self.line_count().checked_ilog10().unwrap_or(0) + 1) as u16
    }

    fn require(&mut self, offset: usize) {
        
    }


    /// Appends the bytes to the last Block.
    ///
    /// Creates new blocks as needed when the last block becomes full.
    fn append(&mut self, mut bytes: &[u8]) {
        loop {
            let (remaining_bytes, new_id) = match self.data.last() {
                Some(block) => (block.append(bytes), block.id() + 1),
                None => (Some(bytes), 0)
            };

            if let Some(remaining_bytes) = remaining_bytes {
                self.data.put(new_id);
                bytes = remaining_bytes;
            } else {
                break;
            }
        }
    }

}

/// similar to `BufRead::lines()`
#[derive(Debug)]
pub struct LinesIter<'a> {
    buf: &'a Buffer,
    range: Range<usize>,
}
impl<'a> Iterator for LinesIter<'a> {
    type Item = Line<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.range.is_empty() {
            return None;
        }

        let curr = self.range.start;
        let line = (curr, self.buf.line_at(curr)?);
        self.range.start += 1;
        Some(line)
    }
}

impl<'a> DoubleEndedIterator for LinesIter<'a> {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.range.is_empty() {
            return None;
        }

        self.range.end -= 1;
        let curr = self.range.end;
        let line = (curr, self.buf.line_at(curr)?);

        Some(line)
    }
}
/*

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(bytes: &[u8]) -> Buffer {
        Buffer::from_bytes(Vec::from(bytes))
    }

    #[test]
    fn buffer_lines_iter() {
        let buf = buffer(b"first line\nsecond line\nthird line");
        let mut iter = buf.lines_from(0);

        assert!(!buf.is_reading());
        assert_eq!(buf.line_count(), 3);
        assert_eq!(iter.next(), Some((0, &b"first line"[..])));
        assert_eq!(iter.next(), Some((1, &b"second line"[..])));
        assert_eq!(iter.next(), Some((2, &b"third line"[..])));
    }

    #[test]
    fn buffer_lines_handles_crnl() {
        let buf = buffer(b"first line\r\nsecond\rline\r\nthird line\n\r");

        assert_eq!(buf.line_count(), 4);
        assert_eq!(buf.line_at(0), Some(&b"first line"[..]));
        assert_eq!(buf.line_at(1), Some(&b"second\rline"[..]));
        assert_eq!(buf.line_at(2), Some(&b"third line"[..]));
        assert_eq!(buf.line_at(3), Some(&b"\r"[..]));
    }

    #[test]
    fn line_count_handles_empty_and_trailing_newline_input() {
        let buf = buffer(b"a\n\nb\nc");

        assert_eq!(buf.line_count(), 4);
        assert_eq!(buf.line_at(0), Some(&b"a"[..]));
        assert_eq!(buf.line_at(1), Some(&b""[..]));
        assert_eq!(buf.line_at(2), Some(&b"b"[..]));
        assert_eq!(buf.line_at(3), Some(&b"c"[..]));
    }

    #[test]
    fn buffer_accumulates_bytes() {
        let mut buf = Buffer::default();

        buf.append_bytes(b"hello");
        assert_eq!(buf.line_count(), 1);
        assert_eq!(buf.line_at(0), Some(&b"hello"[..]));

        buf.append_bytes(b" world\n");
        assert_eq!(buf.line_count(), 1);
        assert_eq!(buf.line_at(0), Some(&b"hello world"[..]));

        buf.append_bytes(b"!!!");
        assert_eq!(buf.line_count(), 2);
        assert_eq!(buf.line_at(0), Some(&b"hello world"[..]));
        assert_eq!(buf.line_at(1), Some(&b"!!!"[..]));

        buf.append_bytes(b"\nabcde\nfg");
        assert_eq!(buf.line_at(1), Some(&b"!!!"[..]));
        assert_eq!(buf.line_at(2), Some(&b"abcde"[..]));
        assert_eq!(buf.line_at(3), Some(&b"fg"[..]));
    }
}
*/
