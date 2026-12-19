use std::{
    cmp, collections::BTreeMap, io::{self, ErrorKind, Read, Write},
};

use arrayvec::ArrayVec;

type BlockId = usize;

const BLOCK_SIZE: usize = 16 * 1024;
const DEFAULT_CACHE_CAPACITY: usize = 64;

#[derive(Debug)]
pub struct Block {
    id: BlockId,
    data: ArrayVec<u8, BLOCK_SIZE>,

    prev: Option<BlockId>,
    next: Option<BlockId>,
}

impl Block {
    fn new(id: BlockId) -> Block {
        Block {
            id,
            data: ArrayVec::new(),
            prev: None,
            next: None,
        }
    }

    pub fn id(&self) -> usize { self.id }
    pub fn data(&self) -> &[u8] { &self.data }
    pub fn len(&self) -> usize { self.data.len() }
    pub fn offset(&self) -> usize { self.id * BLOCK_SIZE }

    pub fn is_full(&self) -> bool { self.data.is_full() }

    /// Appends bytes to the block.
    ///
    /// Returns any bytes that could not be appended if the block becomes full.
    pub fn append<'a>(&mut self, bytes: &'a [u8]) -> Option<&'a [u8]> {
        let avaliable = self.data.remaining_capacity();
        let bytes_to_append = cmp::min(avaliable, bytes.len());
        self.data.try_extend_from_slice(&bytes[..bytes_to_append]).unwrap();
        (avaliable < bytes.len()).then_some(&bytes[bytes_to_append..])
    }

    /// Reads bytes from reader, appends at most n bytes to the block.
    fn append_from(&mut self, reader: &mut impl Read, n: usize) 
    -> io::Result<(AppendFromResult, usize)> {
        let bytes_to_append = cmp::min(self.data.remaining_capacity(), n);
        let mut reader = reader.take(bytes_to_append as u64);

        let mut nbytes = 0;
        while nbytes < bytes_to_append {
            let result = std::io::copy(reader.by_ref(), &mut self.data);
            let written = match result {
                Ok(0) => {
                    return Ok((AppendFromResult::Eof, nbytes))
                },
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            nbytes += written as usize;
        }

        Ok((AppendFromResult::Success, nbytes))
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

    pub fn last(&mut self) -> Option<&mut Block> {
        self.blocks.last_entry().map(|entry| entry.into_mut())
    }

    pub fn contains(&self, id: BlockId) -> bool {
        self.blocks.contains_key(&id)
    }

    pub fn get(&mut self, offset: usize) -> Option<&mut Block> {
        let id = offset_to_id(offset);

        let block = self.blocks.get_mut(&id)?;
        let head = self.head.unwrap();

        if head != id {
            // move block to the head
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

        Some(self.get_without_update(id))
    }

    pub fn put(&mut self, id: BlockId) -> &mut Block {
        if let Some(capacity) = self.capacity 
            && self.blocks.len() == capacity {
            self.remove(self.tail.unwrap());
        }
        self.push_front(id);
        self.get_without_update(id)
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
            let bytes_to_read = n - nbytes;
            let (result, bytes) = block.append_from(reader, bytes_to_read)?;

            nbytes += bytes;

            match result {
                AppendFromResult::Success if bytes < bytes_to_read && block.is_full() => {
                    self.put(id + 1);
                },
                AppendFromResult::Eof => return Ok(nbytes),
                _ => ()
            }
        }

        Ok(nbytes)
    }

    fn get_without_update(&mut self, id: BlockId) -> &mut Block {
        debug_assert!(self.contains(id));
        self.blocks.get_mut(&id).unwrap()
    }

    fn push_front(&mut self, id: BlockId) {
        debug_assert!(!self.blocks.contains_key(&id));

        let block_entry = self.blocks
            .entry(id)
            .insert_entry(Block::new(id));
        let block = block_entry.into_mut();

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

    impl Block {
        fn fill_n(&mut self, n: usize) {
            self.append(
                std::iter::repeat_n(b'a', n)
                    .collect::<Vec<u8>>()
                    .as_slice()
            );
        }
    }

    #[test]
    fn block_append() {
        let first = b"first line\nsecond line\nthird line";
        let second = b"fourth line";

        let mut block = Block::new(0);

        let result = block.append(first);
        assert_matches!(result, None);

        let result = block.append(second);
        assert_matches!(result, None);

        assert_eq!(block.len(), first.len() + second.len());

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
        block.fill_n(BLOCK_SIZE - 5);
        let remaining_bytes = block.append(bytes);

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

        let mut reader = Cursor::new(second);
        let (result, bytes) = block.append_from(&mut reader, second.len())?;
        assert_matches!(result, AppendFromResult::Success);
        assert_eq!(bytes, second.len());

        assert_eq!(block.len(), first.len()+ second.len());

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
        block.fill_n(BLOCK_SIZE - 5);

        let mut reader = Cursor::new(str);
        let (result, bytes) = block.append_from(&mut reader, str.len())?;
        assert_matches!(result, AppendFromResult::Success);
        assert_eq!(bytes, 5);

        Ok(())
    }

    #[test]
    fn block_append_from_returns_when_eof() -> io::Result<()> {
        let str = b"hello, world";

        let mut block = Block::new(0);

        let mut reader = Cursor::new(str);
        reader.set_position(str.len()as u64 - 5);
        let (result, bytes) = block.append_from(&mut reader, str.len())?;
        assert_matches!(result, AppendFromResult::Eof);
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
    fn cache_get(){
        let mut cache = cache();

        // 1 -> 2 -> 0
        let block = cache.get(BLOCK_SIZE).unwrap();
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
    fn cache_append() -> io::Result<()> {
        let str = b"lorem ipsum";
        let mut cache = BlockCache::new();

        cache.put(0).fill_n(BLOCK_SIZE - 5);

        let mut reader = Cursor::new(str);
        cache.append_from(&mut reader, str.len())?;

        let block = cache.get_without_update(0);
        assert_eq!(&block.data[BLOCK_SIZE - 5..], &str[..5]);

        let block = cache.get_without_update(1);
        assert_eq!(
            &block.data[..block.len()],
            &str[5..]
        );

        let old_size = block.len();
        let mut reader = Cursor::new(str);
        let bytes = cache.append_from(&mut reader, str.len())?;
        assert_eq!(bytes, str.len());

        let block = cache.get_without_update(1);
        assert_eq!(
            &block.data[old_size..block.len()],
            str
        );

        Ok(())
    }

}
