use std::{
    cmp, collections::BTreeMap, io::{self, ErrorKind, Read},
};

type BlockId = usize;

pub const BLOCK_SIZE: usize = 16 * 1024;
const DEFAULT_CACHE_CAPACITY: usize = 64;

#[derive(Debug)]
pub struct Block {
    id: BlockId,
    data: [u8; BLOCK_SIZE],
    size: usize,
    nlines: usize,

    prev: Option<BlockId>,
    next: Option<BlockId>,
}

impl Block {
    fn new(id: BlockId) -> Block {
        Block {
            id,
            data: [0; BLOCK_SIZE],
            size: 0,
            nlines: 0,
            prev: None,
            next: None,
        }
    }

    pub fn data(&self) -> &[u8] {
        &self.data[..self.size]
    }


    pub fn offset(&self) -> usize {
        self.id * BLOCK_SIZE
    }

    /// Returns the number of lines, including a final line without a trailing '\n'.
    pub fn nlines(&self) -> usize {
        self.nlines
    }

    /// Appends bytes to the block.
    ///
    /// Returns any bytes that could not be appended if the block becomes full.
    fn append<'a>(&mut self, bytes: &'a [u8]) -> Option<&'a [u8]> {
        if self.size > 0 && self.data[self.size - 1] == b'\n' {
            self.nlines -= 1;
        }

        let remaining = BLOCK_SIZE - self.size;
        let bytes_to_append = cmp::min(remaining, bytes.len());
        for c in &bytes[..bytes_to_append] {
            if *c == b'\n' {
                self.nlines += 1;
            }
            self.data[self.size] = *c;
            self.size += 1;
        }

        self.nlines += 1;
        (remaining < bytes.len()).then_some(&bytes[bytes_to_append..])
    }

    /// Appends at most n bytes to the block.
    fn append_from(&mut self, reader: &mut impl Read, n: usize) 
    -> io::Result<(AppendFromResult, usize)> {
        if self.size > 0 && self.data[self.size - 1] == b'\n' {
            self.nlines -= 1;
        }

        let remaining = BLOCK_SIZE - self.size;
        let bytes_to_append = cmp::min(remaining, n);

        let mut nbytes = 0;
        let mut is_eof = false;
        while nbytes < bytes_to_append {
            nbytes += match reader.read(&mut self.data[self.size..]) {
                Ok(0) => {
                    is_eof = true;
                    break;
                }, // EOF
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
        }
        self.size += nbytes;

        self.nlines += self.data[self.size - nbytes..self.size]
            .iter()
            .filter(|c| **c == b'\n')
            .count() + 1;

        Ok(
            (if is_eof {AppendFromResult::Eof} 
            else {AppendFromResult::Success},
            nbytes)
        )
    }
}

#[derive(Debug)]
enum AppendFromResult {
    Success,
    Eof,
}


const fn offset_to_id(offset: usize) -> BlockId {
    offset / BLOCK_SIZE
}

/// LRU block cache
#[derive(Debug)]
pub struct BlockCache {
    blocks: BTreeMap<BlockId, Block>,
    head: Option<BlockId>,              // MRU
    tail: Option<BlockId>,              // LRU
    capacity: Option<usize>,
}

impl BlockCache {
    pub fn new() -> Self {
        Self::with_capacity(Some(DEFAULT_CACHE_CAPACITY))
    }

    pub fn with_capacity(capacity: Option<usize>) -> Self {
        Self {
            blocks: BTreeMap::new(),
            head: None,
            tail: None,
            capacity,
        }
    }

    /// Returns how many bytes can append to this cache.
    pub fn capacity_bytes(&self) -> Option<usize> {
        self.capacity.map(|cap| cap * BLOCK_SIZE)
    }

    pub fn require(&mut self, offset: usize) -> &mut Block {
        let id = offset_to_id(offset);
        if !self.contains(id) {
            self.put(id);
        }
        self.get_without_update(id)
    }

    pub fn last(&mut self) -> Option<&mut Block> {
        self.blocks.last_entry().map(|entry| entry.into_mut())
    }

    /// Appends the bytes to the last Block.
    ///
    /// Creates new blocks as needed when the last block becomes full.
    pub fn append(&mut self, mut bytes: &[u8]) {
        loop {
            let (remaining_bytes, new_id) = match self.last() {
                Some(block) => (block.append(bytes), block.id + 1),
                None => (Some(bytes), 0)
            };

            if let Some(remaining_bytes) = remaining_bytes {
                self.put(new_id);
                bytes = remaining_bytes;
            } else {
                break;
            }
        }
    }

    pub fn append_from(
        &mut self,
        reader: &mut impl Read,
        n: usize
    ) -> io::Result<usize> {
        let mut nbytes: usize = 0;

        if self.last().is_none() {
            self.put(0);
        }
        
        while nbytes < n {
            let block = self.last().unwrap();
            let id = block.id;
            let (result, bytes) = block.append_from(reader, n)?;

            nbytes += bytes;

            match result {
                AppendFromResult::Success if bytes < n => self.put(id + 1),
                AppendFromResult::Eof => return Ok(nbytes),
                _ => ()
            }
        }

        Ok(nbytes)
    }

    fn contains(&self, id: BlockId) -> bool {
        self.blocks.contains_key(&id)
    }

    fn get_without_update(&mut self, id: BlockId) -> &mut Block {
        debug_assert!(self.contains(id));
        self.blocks.get_mut(&id).unwrap()
    }

    fn get(&mut self, id: BlockId) -> &mut Block {
        debug_assert!(self.contains(id));

        let block = self.blocks.get_mut(&id).unwrap();
        let head = self.head.unwrap();

        if head != id {
            let (next, prev) = (block.next, block.prev);

            block.next = Some(head);
            block.prev = None;

            self.get_without_update(prev.unwrap()).next = next;

            match next {
                Some(id) => self.get_without_update(id).prev = prev,
                None => self.tail = prev
            };

            self.get_without_update(head).prev = Some(id);
            self.head = Some(id);
        }

        self.get_without_update(id)
    }

    fn put(&mut self, id: BlockId) {
        if let Some(capacity) = self.capacity 
            && self.blocks.len() == capacity {
            self.remove(self.tail.unwrap());
        }
        self.push_front(id)
    }

    fn push_front(&mut self, id: BlockId) {
        let block = self.blocks
            .entry(id)
            .insert_entry(Block::new(id))
            .into_mut();

        block.next = self.head;
        if let Some(head) = self.head {
            self.get_without_update(head).prev = Some(id);
        }

        self.head = Some(id);
        if self.tail.is_none() {
            self.tail = Some(id);
        }
    }

    fn remove(&mut self, id: BlockId) {
        let Some(block) = self.blocks.get(&id) else {
            return;
        };

        let (next, prev) = (block.next, block.prev);

        match prev {
            Some(id) => self.get_without_update(id).next = next,
            None => self.head = next
        };
        
        match next {
            Some(id) => self.get_without_update(id).prev = prev,
            None => self.tail = prev
        };

        self.blocks.remove(&id);
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{assert_matches, io::Cursor};

    #[test]
    fn block_append() {
        let first = b"first line\nsecond line\nthird line";
        let second = b"fourth line";

        let mut block = Block::new(0);

        let result = block.append(first);
        assert_matches!(result, None);
        assert_eq!(block.nlines, 3);

        let result = block.append(second);
        assert_matches!(result, None);
        assert_eq!(block.nlines, 4);

        assert_eq!(block.size, first.len() + second.len());

        let mut i = 0;
        first.iter().for_each(|c| {
            assert_eq!(block.data[i], *c);
            i += 1;
        });
        second.iter().for_each(|c| {
            assert_eq!(block.data[i], *c);
            i += 1;
        });
    }

    #[test]
    fn block_append_returns_when_full() {
        let bytes = b"first line\nsecond line\nthird line";

        let mut block = Block::new(0);
        block.size = BLOCK_SIZE - 5;
        let remaining_bytes = block.append(bytes);

        assert_eq!(block.nlines, 1);
        assert_matches!(remaining_bytes, Some(_));
        assert_eq!(remaining_bytes.unwrap(), &bytes[5..])
    }

    #[test]
    fn block_append_from() -> io::Result<()>{
        let first = b"first line\nsecond line\nthird line";
        let second = b"fourth line";

        let mut block = Block::new(0);

        let mut reader = Cursor::new(first);
        let (result, bytes) = block.append_from(&mut reader, first.len())?;
        assert_matches!(result, AppendFromResult::Success);
        assert_eq!(bytes, first.len());
        assert_eq!(block.nlines, 3);

        let mut reader = Cursor::new(second);
        let (result, bytes) = block.append_from(&mut reader, second.len())?;
        assert_matches!(result, AppendFromResult::Success);
        assert_eq!(bytes, second.len());
        assert_eq!(block.nlines, 4);

        assert_eq!(block.size, first.len() + second.len());

        let mut i = 0;
        first.iter().for_each(|c| {
            assert_eq!(block.data[i], *c);
            i += 1;
        });
        second.iter().for_each(|c| {
            assert_eq!(block.data[i], *c);
            i += 1;
        });

        Ok(())
    }

    #[test]
    fn block_append_from_returns_when_full() -> io::Result<()> {
        let str = b"first line\nsecond line\nthird line";

        let mut block = Block::new(0);
        block.size = BLOCK_SIZE - 5;

        let mut reader = Cursor::new(str);
        let (result, bytes) = block.append_from(&mut reader, str.len())?;
        assert_matches!(result, AppendFromResult::Success);
        assert_eq!(block.nlines, 1);
        assert_eq!(bytes, 5);

        Ok(())
    }

    #[test]
    fn block_append_from_returns_when_eof() -> io::Result<()> {
        let str = b"hello, world";

        let mut block = Block::new(0);

        let mut reader = Cursor::new(str);
        reader.set_position(str.len() as u64 - 5);
        let (result, bytes) = block.append_from(&mut reader, str.len())?;
        assert_matches!(result, AppendFromResult::Eof);
        assert_eq!(block.nlines, 1);
        assert_eq!(bytes, 5);

        Ok(())
    }

    fn cache() -> BlockCache {
        let mut cache = BlockCache::with_capacity(Some(4));

        cache.push_front(0);
        cache.push_front(1);
        cache.push_front(2);

        // 2 -> 1 -> 0
        cache
    }

    #[test]
    fn cache_add() {
        let mut cache = cache();
        assert_matches!(cache.head, Some(2));
        assert_matches!(cache.tail, Some(0));

        let mut block = cache.get_without_update(cache.head.unwrap());
        let mut next = block.next;
        assert_eq!(block.id, 2);
        assert_matches!(block.prev, None);
        assert_matches!(block.next, Some(1));

        block = cache.get_without_update(next.unwrap());
        next = block.next;
        assert_eq!(block.id, 1);
        assert_matches!(block.prev, Some(2));
        assert_matches!(block.next, Some(0));

        block = cache.get_without_update(next.unwrap());
        assert_eq!(block.id, 0);
        assert_matches!(block.prev, Some(1));
        assert_matches!(block.next, None);
    }

    #[test]
    fn cache_put() {
        let mut cache = cache();

        // 3 -> 2 -> 1 -> 0
        cache.put(3);
        assert_matches!(cache.head, Some(3));
        assert_matches!(cache.tail, Some(0));

        let block = cache.get_without_update(cache.head.unwrap());
        assert_matches!(block.prev, None);
        assert_matches!(block.next, Some(2));

        let block = cache.get_without_update(2);
        assert_matches!(block.prev, Some(3));
        assert_matches!(block.next, Some(1));

        // remove LRU
        // 4 -> 3 -> 2 -> 1
        cache.put(4);
        assert_matches!(cache.head, Some(4));
        assert_matches!(cache.tail, Some(1));

        let block = cache.get_without_update(cache.head.unwrap());
        assert_matches!(block.prev, None);
        assert_matches!(block.next, Some(3));

        let block = cache.get_without_update(1);
        assert_matches!(block.prev, Some(2));
        assert_matches!(block.next, None);
    }

    #[test]
    fn cache_get() {
        let mut cache = cache();

        // 1 -> 2 -> 0
        let block = cache.get(1);
        assert_matches!(block.prev, None);
        assert_matches!(block.next, Some(2));
        assert_matches!(cache.head, Some(1));
        assert_matches!(cache.tail, Some(0));

        let block = cache.get_without_update(2);
        assert_matches!(block.prev, Some(1));
        assert_matches!(block.next, Some(0));

        let block = cache.get_without_update(0);
        assert_matches!(block.prev, Some(2));
        assert_matches!(block.next, None);
    }

    #[test]
    fn cache_require() {
        let mut cache = cache();

        let block = cache.require(BLOCK_SIZE);
        assert_matches!(block.prev, Some(2));
        assert_matches!(block.next, Some(0));

        // 3 -> 2 -> 1 -> 0
        let block = cache.require(BLOCK_SIZE * 3);
        assert_matches!(block.prev, None);
        assert_matches!(block.next, Some(2));
    }

    #[test]
    fn cache_append() -> io::Result<()> {
        let str = b"lorem ipsum";
        let mut cache = BlockCache::new();

        cache.put(0);
        cache.get(0).size = BLOCK_SIZE - 5;

        cache.append(str);

        let block = cache.get(0);
        assert_eq!(&block.data[BLOCK_SIZE - 5..], &str[..5]);

        let block = cache.get(1);
        assert_eq!(
            &block.data[..block.size],
            &str[5..]
        );

        let old_size = block.size;
        let mut reader = Cursor::new(str);
        let bytes = cache.append_from(&mut reader, str.len())?;
        assert_eq!(bytes, str.len());

        let block = cache.get(1);
        assert_eq!(
            &block.data[old_size..block.size],
            str
        );

        Ok(())
    }

}
