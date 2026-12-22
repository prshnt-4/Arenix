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

        //layout is valid and its size !=0
        let ptr = unsafe { alloc(layout) };

        let base = NonNull::new(ptr)?;

        Some(Self {
            base,
            capacity,
            cursor: 0,
            layout,
        })
    }
}

impl Drop for Chunk {
    fn drop(&mut self) {
        unsafe {
            // chunk owns this alloc and retain its og layout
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
        assert_eq!(chunk.cursor, 0)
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
}
