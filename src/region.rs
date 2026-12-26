use crate::chunk::Chunk;
use std::ptr::NonNull;

const DEFAULT_CAPACITY: usize = 64 * 1024;

pub(crate) struct RaRegion {
    chunks: Vec<Chunk>,
    active_chunk: usize,

    capacity: usize,
    max_capacity: usize,
    bytes_requested: u64,
    bytes_used: u64,
    bytes_reserved: u64,
    peak_bytes_used: u64,
    slow_path_count: u64,
}

impl RaRegion {
    pub(crate) fn new(capacity: usize, max_capacity: usize) -> Option<Self> {
        if max_capacity != 0 && max_capacity < capacity {
            return None;
        }

        let capacity = if capacity == 0 {
            if max_capacity == 0 {
                DEFAULT_CAPACITY
            } else {
                DEFAULT_CAPACITY.min(max_capacity)
            }
        } else {
            capacity
        };

        let mut chunks = Vec::new();

        chunks.try_reserve_exact(1).ok()?;

        let initial_chunk = Chunk::new(capacity)?;

        chunks.push(initial_chunk);

        let metadata_bytes = chunks
            .capacity()
            .checked_mul(std::mem::size_of::<Chunk>())?
            .checked_add(std::mem::size_of::<Self>())?;

        let bytes_reserved = capacity.checked_add(metadata_bytes)?;

        Some(Self {
            chunks,
            active_chunk: 0,
            capacity,
            max_capacity,
            bytes_requested: 0,
            bytes_used: 0,
            bytes_reserved: u64::try_from(bytes_reserved).ok()?,
            peak_bytes_used: 0,
            slow_path_count: 0,
        })
    }

    pub(crate) fn try_alloc(&mut self, size: usize, align: usize) -> Option<NonNull<u8>> {
        let chunk = self.chunks.get_mut(self.active_chunk)?;

        let end = chunk.allocation_end(size, align)?;
        let additional_used = end.checked_sub(chunk.cursor())?;
        let additional_used = u64::try_from(additional_used).ok()?;

        let requested = u64::try_from(size).ok()?;
        let new_requested = self.bytes_requested.checked_add(requested)?;
        let new_used = self.bytes_used.checked_add(additional_used)?;

        if self.max_capacity != 0 {
            let max_capacity = u64::try_from(self.max_capacity).ok()?;

            if new_used > max_capacity {
                return None;
            }
        }

        let ptr = chunk.try_alloc(size, align)?;

        self.bytes_requested = new_requested;
        self.bytes_used = new_used;
        self.peak_bytes_used = self.peak_bytes_used.max(new_used);

        Some(ptr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_region() {
        let region = RaRegion::new(4096, 8192).unwrap();

        assert_eq!(region.capacity, 4096);
        assert_eq!(region.max_capacity, 8192);
        assert_eq!(region.chunks.len(), 1);
        assert_eq!(region.active_chunk, 0);
    }

    #[test]
    fn invalid_configuration() {
        assert!(RaRegion::new(8192, 4096).is_none());
    }

    #[test]
    fn default_capacity() {
        let region = RaRegion::new(0, 0).unwrap();

        assert_eq!(region.capacity, DEFAULT_CAPACITY);
    }

    #[test]
    fn limited_default_capacity() {
        let region = RaRegion::new(0, 4096).unwrap();

        assert_eq!(region.capacity, 4096);
    }

    #[test]
    fn unbounded_capacity() {
        let region = RaRegion::new(4096, 0).unwrap();

        assert_eq!(region.capacity, 4096);
        assert_eq!(region.max_capacity, 0);
    }

    #[test]
    fn initial_statistics() {
        let region = RaRegion::new(4096, 8192).unwrap();

        assert_eq!(region.bytes_requested, 0);
        assert_eq!(region.bytes_used, 0);
        assert_eq!(region.peak_bytes_used, 0);
        assert_eq!(region.slow_path_count, 0);
    }

    #[test]
    fn initial_reserved_memory() {
        let region = RaRegion::new(4096, 8192).unwrap();

        assert!(region.bytes_reserved > 4096);
    }

    #[test]
    fn impossible_capacity() {
        assert!(RaRegion::new(usize::MAX, 0).is_none());
    }

    #[test]
    fn basic_region_allocation() {
        let mut region = RaRegion::new(4096, 8192).unwrap();

        let ptr = region.try_alloc(16, 8).unwrap();

        assert_eq!(ptr.as_ptr().addr() % 8, 0);
        assert_eq!(region.bytes_requested, 16);
        assert_eq!(region.bytes_used, 16);
        assert_eq!(region.peak_bytes_used, 16);
        assert_eq!(region.slow_path_count, 0);
    }

    #[test]
    fn region_allocation_with_padding() {
        let mut region = RaRegion::new(4096, 8192).unwrap();

        region.try_alloc(13, 1).unwrap();
        region.try_alloc(8, 8).unwrap();

        assert_eq!(region.bytes_requested, 21);
        assert_eq!(region.bytes_used, 24);
        assert_eq!(region.peak_bytes_used, 24);
        assert_eq!(region.chunks[0].cursor(), 24);
    }

    #[test]
    fn reserved_memory_unchanged() {
        let mut region = RaRegion::new(4096, 8192).unwrap();

        let initial_reserved = region.bytes_reserved;

        region.try_alloc(128, 16).unwrap();
        region.try_alloc(256, 32).unwrap();

        assert_eq!(region.bytes_reserved, initial_reserved);
        assert_eq!(region.chunks.len(), 1);
        assert_eq!(region.slow_path_count, 0);
    }

    #[test]
    fn region_capacity_exhaustion() {
        let mut region = RaRegion::new(64, 64).unwrap();

        region.try_alloc(48, 1).unwrap();

        assert!(region.try_alloc(17, 1).is_none());

        assert_eq!(region.bytes_requested, 48);
        assert_eq!(region.bytes_used, 48);
        assert_eq!(region.peak_bytes_used, 48);
        assert_eq!(region.chunks[0].cursor(), 48);

        assert!(region.try_alloc(16, 1).is_some());
        assert_eq!(region.bytes_used, 64);
    }

    #[test]
    fn region_invalid_alignment() {
        let mut region = RaRegion::new(64, 128).unwrap();

        assert!(region.try_alloc(8, 3).is_none());
        assert!(region.try_alloc(8, 8192).is_none());

        assert_eq!(region.bytes_requested, 0);
        assert_eq!(region.bytes_used, 0);
        assert_eq!(region.peak_bytes_used, 0);
        assert_eq!(region.chunks[0].cursor(), 0);
    }
    #[test]
    fn region_allocation_overflow() {
        let mut region = RaRegion::new(64, 0).unwrap();

        region.try_alloc(8, 1).unwrap();

        assert!(region.try_alloc(usize::MAX, 1).is_none());

        assert_eq!(region.bytes_requested, 8);
        assert_eq!(region.bytes_used, 8);
        assert_eq!(region.peak_bytes_used, 8);
        assert_eq!(region.chunks[0].cursor(), 8);
    }

    #[test]
    fn region_statistics_overflow() {
        let mut region = RaRegion::new(64, 0).unwrap();

        region.bytes_requested = u64::MAX;

        assert!(region.try_alloc(8, 1).is_none());

        assert_eq!(region.bytes_requested, u64::MAX);
        assert_eq!(region.bytes_used, 0);
        assert_eq!(region.chunks[0].cursor(), 0);
    }
}
