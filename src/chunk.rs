use std::alloc::{Layout, alloc, dealloc};
use std::ptr::NonNull;

pub(crate) struct Chunk {
    base: NonNull<u8>,
    capacity: usize,
    cursor: usize,
    layout: Layout,
}

impl Chunk {
    pub(crate) fn new(capacity: usize) -> Option<Self> {
        if capacity == 0 {
            return None;
        }

        let layout = Layout::from_size_align(capacity, 4096).ok()?;

        // SAFETY: The layout is valid and its size is non-zero.
        let ptr = unsafe { alloc(layout) };

        let base = NonNull::new(ptr)?;

        Some(Self {
            base,
            capacity,
            cursor: 0,
            layout,
        })
    }

    fn aligned_offset(cursor: usize, align: usize) -> Option<usize> {
        let align = if align == 0 { 1 } else { align };

        if !align.is_power_of_two() || align > 4096 {
            return None;
        }

        let mask = align - 1;
        let offset = cursor.checked_add(mask)? & !mask;

        Some(offset)
    }

    pub(crate) fn allocation_end(&self, size: usize, align: usize) -> Option<usize> {
        let start = Self::aligned_offset(self.cursor, align)?;
        let end = start.checked_add(size)?;

        if end > self.capacity {
            return None;
        }

        Some(end)
    }

    pub(crate) fn cursor(&self) -> usize {
        self.cursor
    }

    pub(crate) fn reset(&mut self) {
        self.cursor = 0;
    }

    pub(crate) fn capacity(&self) -> usize {
        self.capacity
    }

    pub(crate) fn remaining_capacity(&self) -> usize {
        self.capacity - self.cursor
    }

    pub(crate) fn base_ptr(&self) -> NonNull<u8> {
        self.base
    }

    pub(crate) fn try_alloc(&mut self, size: usize, align: usize) -> Option<NonNull<u8>> {
        let start = Self::aligned_offset(self.cursor, align)?;
        let end = start.checked_add(size)?;

        if end > self.capacity {
            return None;
        }

        // SAFETY: The chunk owns a live allocation and start is at most capacity.
        let ptr = unsafe { self.base.as_ptr().add(start) };
        let ptr = NonNull::new(ptr)?;

        self.cursor = end;

        Some(ptr)
    }
}

impl Drop for Chunk {
    fn drop(&mut self) {
        // SAFETY: The chunk owns this allocation and retains its original layout.
        unsafe {
            dealloc(self.base.as_ptr(), self.layout);
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn valid_capacity() {
        let chunk = Chunk::new(4096).unwrap();

        assert_eq!(chunk.capacity, 4096);
        assert_eq!(chunk.cursor, 0);
    }

    #[test]
    fn zero_capacity() {
        assert!(Chunk::new(0).is_none());
    }

    #[test]
    fn impossible_capacity() {
        assert!(Chunk::new(usize::MAX).is_none());
    }

    #[test]
    fn base_alignment() {
        let chunk = Chunk::new(4096).unwrap();

        assert_eq!(chunk.base.as_ptr().addr() % 4096, 0);
    }

    #[test]
    fn initial_cursor() {
        let chunk = Chunk::new(8192).unwrap();

        assert_eq!(chunk.cursor, 0);
    }

    #[test]
    fn memory_read_write() {
        let chunk = Chunk::new(4096).unwrap();
        let ptr = chunk.base.as_ptr();

        unsafe {
            ptr.write(42);
            ptr.add(4095).write(99);

            assert_eq!(ptr.read(), 42);
            assert_eq!(ptr.add(4095).read(), 99);
        }
    }

    #[test]
    fn valid_alignment() {
        assert_eq!(Chunk::aligned_offset(0, 8), Some(0));
        assert_eq!(Chunk::aligned_offset(13, 8), Some(16));
        assert_eq!(Chunk::aligned_offset(16, 8), Some(16));
        assert_eq!(Chunk::aligned_offset(17, 16), Some(32));
    }

    #[test]
    fn zero_alignment() {
        assert_eq!(Chunk::aligned_offset(13, 0), Some(13));
    }

    #[test]
    fn invalid_alignment() {
        assert_eq!(Chunk::aligned_offset(10, 3), None);
        assert_eq!(Chunk::aligned_offset(10, 8192), None);
    }

    #[test]
    fn maximum_alignment() {
        assert_eq!(Chunk::aligned_offset(1, 4096), Some(4096));
        assert_eq!(Chunk::aligned_offset(4096, 4096), Some(4096));
    }

    #[test]
    fn alignment_overflow() {
        assert_eq!(Chunk::aligned_offset(usize::MAX, 8), None);
        assert_eq!(Chunk::aligned_offset(usize::MAX, 1), Some(usize::MAX));
    }

    #[test]
    fn basic_allocation() {
        let mut chunk = Chunk::new(64).unwrap();

        let ptr = chunk.try_alloc(8, 8).unwrap();

        assert_eq!(ptr, chunk.base);
        assert_eq!(chunk.cursor, 8);
    }

    #[test]
    fn sequential_allocation() {
        let mut chunk = Chunk::new(64).unwrap();

        let first = chunk.try_alloc(8, 8).unwrap();
        let second = chunk.try_alloc(8, 8).unwrap();

        assert_eq!(second.as_ptr().addr() - first.as_ptr().addr(), 8);
        assert_eq!(chunk.cursor, 16);
    }

    #[test]
    fn allocation_with_padding() {
        let mut chunk = Chunk::new(64).unwrap();

        chunk.try_alloc(13, 1).unwrap();

        let ptr = chunk.try_alloc(8, 8).unwrap();

        assert_eq!(ptr.as_ptr().addr() % 8, 0);
        assert_eq!(ptr.as_ptr().addr() - chunk.base.as_ptr().addr(), 16);
        assert_eq!(chunk.cursor, 24);
    }

    #[test]
    fn exact_capacity_allocation() {
        let mut chunk = Chunk::new(64).unwrap();

        assert!(chunk.try_alloc(64, 1).is_some());
        assert_eq!(chunk.cursor, 64);
    }

    #[test]
    fn insufficient_capacity() {
        let mut chunk = Chunk::new(64).unwrap();

        chunk.try_alloc(48, 1).unwrap();

        assert!(chunk.try_alloc(17, 1).is_none());
        assert_eq!(chunk.cursor, 48);

        assert!(chunk.try_alloc(16, 1).is_some());
        assert_eq!(chunk.cursor, 64);
    }

    #[test]
    fn invalid_allocation_alignment() {
        let mut chunk = Chunk::new(64).unwrap();

        assert!(chunk.try_alloc(8, 3).is_none());
        assert!(chunk.try_alloc(8, 8192).is_none());
        assert_eq!(chunk.cursor, 0);
    }

    #[test]
    fn allocation_size_overflow() {
        let mut chunk = Chunk::new(64).unwrap();

        chunk.try_alloc(8, 1).unwrap();

        assert!(chunk.try_alloc(usize::MAX, 1).is_none());
        assert_eq!(chunk.cursor, 8);
    }

    #[test]
    fn zero_size_allocation() {
        let mut chunk = Chunk::new(64).unwrap();

        let ptr = chunk.try_alloc(0, 8).unwrap();

        assert_eq!(ptr.as_ptr().addr() % 8, 0);
        assert_eq!(chunk.cursor, 0);
    }

    #[test]
    fn zero_size_at_capacity() {
        let mut chunk = Chunk::new(64).unwrap();

        chunk.try_alloc(64, 1).unwrap();

        let ptr = chunk.try_alloc(0, 8).unwrap();

        assert_eq!(ptr.as_ptr().addr() % 8, 0);
        assert_eq!(chunk.cursor, 64);
    }

    #[test]
    fn allocation_memory_integrity() {
        let mut chunk = Chunk::new(64).unwrap();

        let first = chunk.try_alloc(16, 8).unwrap();
        let second = chunk.try_alloc(16, 8).unwrap();

        unsafe {
            for i in 0..16 {
                first.as_ptr().add(i).write(42);
                second.as_ptr().add(i).write(99);
            }

            for i in 0..16 {
                assert_eq!(first.as_ptr().add(i).read(), 42);
                assert_eq!(second.as_ptr().add(i).read(), 99);
            }
        }

        assert_eq!(chunk.cursor, 32);
    }

    #[test]
    fn all_supported_alignments() {
        let mut chunk = Chunk::new(65536).unwrap();

        for power in 0..=12 {
            let align = 1_usize << power;

            let ptr = chunk.try_alloc(7, align).unwrap();

            assert_eq!(ptr.as_ptr().addr() % align, 0);
        }
    }

    #[test]
    fn remaining_capacity_after_allocation() {
        let mut chunk = Chunk::new(64).unwrap();

        assert_eq!(chunk.remaining_capacity(), 64);

        chunk.try_alloc(48, 1).unwrap();

        assert_eq!(chunk.remaining_capacity(), 16);
    }

    #[test]
    fn remaining_capacity_after_padding() {
        let mut chunk = Chunk::new(64).unwrap();

        chunk.try_alloc(13, 1).unwrap();
        chunk.try_alloc(8, 8).unwrap();

        assert_eq!(chunk.remaining_capacity(), 40);
    }

    #[test]
    fn remaining_capacity_full_chunk() {
        let mut chunk = Chunk::new(64).unwrap();

        chunk.try_alloc(64, 1).unwrap();

        assert_eq!(chunk.remaining_capacity(), 0);
    }

    #[test]
    fn chunk_cursor_reset() {
        let mut chunk = Chunk::new(64).unwrap();

        chunk.try_alloc(32, 1).unwrap();
        chunk.reset();

        assert_eq!(chunk.cursor(), 0);
        assert_eq!(chunk.remaining_capacity(), 64);
    }

    #[test]
    fn chunk_reset_preserves_address() {
        let mut chunk = Chunk::new(64).unwrap();

        let address = chunk.base_ptr().as_ptr().addr();

        chunk.try_alloc(32, 1).unwrap();
        chunk.reset();

        assert_eq!(chunk.base_ptr().as_ptr().addr(), address);
        assert_eq!(chunk.capacity(), 64);
    }

    #[test]
    fn chunk_allocation_after_reset() {
        let mut chunk = Chunk::new(64).unwrap();

        let first = chunk.try_alloc(64, 1).unwrap();

        chunk.reset();

        let second = chunk.try_alloc(64, 1).unwrap();

        assert_eq!(first, second);
        assert_eq!(chunk.cursor(), 64);
    }
}
