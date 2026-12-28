use crate::chunk::Chunk;
use std::alloc::Layout;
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

    fn growth_capacity(current: usize, requested: usize) -> usize {
        let doubled = current.checked_mul(2).unwrap_or(current);

        doubled.max(requested).max(1)
    }

    fn growth_used(&self, size: usize) -> Option<u64> {
        let chunk = self.chunks.get(self.active_chunk)?;
        let tail = u64::try_from(chunk.remaining_capacity()).ok()?;
        let requested = u64::try_from(size).ok()?;

        let additional_used = tail.checked_add(requested)?;
        let new_used = self.bytes_used.checked_add(additional_used)?;

        if self.max_capacity != 0 {
            let max_capacity = u64::try_from(self.max_capacity).ok()?;

            if new_used > max_capacity {
                return None;
            }
        }

        Some(new_used)
    }

    fn try_alloc_slow(&mut self, size: usize, align: usize) -> Option<NonNull<u8>> {
        let new_used = self.growth_used(size)?;

        let current_capacity = self.chunks.get(self.active_chunk)?.capacity();

        let new_capacity = Self::growth_capacity(current_capacity, size);

        let requested = u64::try_from(size).ok()?;
        let new_requested = self.bytes_requested.checked_add(requested)?;
        let new_peak = self.peak_bytes_used.max(new_used);
        let new_slow_path_count = self.slow_path_count.checked_add(1)?;

        let mut new_chunk = Chunk::new(new_capacity).or_else(|| {
            if new_capacity != size {
                Chunk::new(size)
            } else {
                None
            }
        })?;

        let ptr = new_chunk.try_alloc(size, align)?;

        let old_vector_capacity = self.chunks.capacity();
        let required_capacity = self.chunks.len().checked_add(1)?;

        let mut replacement = Vec::<Chunk>::new();

        let new_vector_capacity = if required_capacity > old_vector_capacity {
            replacement.try_reserve_exact(required_capacity).ok()?;
            replacement.capacity()
        } else {
            old_vector_capacity
        };

        let metadata_growth = new_vector_capacity
            .checked_sub(old_vector_capacity)?
            .checked_mul(std::mem::size_of::<Chunk>())?;

        let additional_reserved = new_chunk.capacity().checked_add(metadata_growth)?;

        let additional_reserved = u64::try_from(additional_reserved).ok()?;

        let new_reserved = self.bytes_reserved.checked_add(additional_reserved)?;

        todo!()
    }

    fn validate_request(size: usize, align: usize) -> bool {
        let align = if align == 0 { 1 } else { align };

        if !align.is_power_of_two() || align > 4096 {
            return false;
        }

        Layout::from_size_align(size, 4096).is_ok()
    }

    pub(crate) fn try_alloc(&mut self, size: usize, align: usize) -> Option<NonNull<u8>> {
        if !Self::validate_request(size, align) {
            return None;
        }

        if size == 0 {
            return self.chunks.first().map(Chunk::base_ptr);
        }

        self.try_alloc_fast(size, align)
    }

    fn try_alloc_fast(&mut self, size: usize, align: usize) -> Option<NonNull<u8>> {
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

    #[test]
    fn geometric_growth() {
        assert_eq!(RaRegion::growth_capacity(64, 16), 128);
        assert_eq!(RaRegion::growth_capacity(128, 32), 256);
    }

    #[test]
    fn large_request_growth() {
        assert_eq!(RaRegion::growth_capacity(64, 1024), 1024);
    }

    #[test]
    fn growth_overflow() {
        assert_eq!(RaRegion::growth_capacity(usize::MAX, 64), usize::MAX);
    }

    #[test]
    fn minimum_growth_capacity() {
        assert_eq!(RaRegion::growth_capacity(0, 0), 1);
    }

    #[test]
    fn growth_used_with_tail() {
        let mut region = RaRegion::new(64, 128).unwrap();

        region.try_alloc(48, 1).unwrap();

        assert_eq!(region.growth_used(32), Some(96));
    }

    #[test]
    fn growth_used_exact_limit() {
        let mut region = RaRegion::new(64, 96).unwrap();

        region.try_alloc(48, 1).unwrap();

        assert_eq!(region.growth_used(32), Some(96));
    }

    #[test]
    fn growth_used_exceeds_limit() {
        let mut region = RaRegion::new(64, 80).unwrap();

        region.try_alloc(48, 1).unwrap();

        assert_eq!(region.growth_used(32), None);
    }

    #[test]
    fn growth_used_unbounded() {
        let mut region = RaRegion::new(64, 0).unwrap();

        region.try_alloc(48, 1).unwrap();

        assert_eq!(region.growth_used(1024), Some(1088));
    }

    #[test]
    fn growth_used_overflow() {
        let mut region = RaRegion::new(64, 0).unwrap();

        region.try_alloc(48, 1).unwrap();

        assert_eq!(region.growth_used(usize::MAX), None);
    }

    #[test]
    fn growth_planning_preserves_state() {
        let mut region = RaRegion::new(64, 128).unwrap();

        region.try_alloc(48, 1).unwrap();

        let reserved = region.bytes_reserved;

        assert_eq!(region.growth_used(32), Some(96));
        assert_eq!(region.bytes_requested, 48);
        assert_eq!(region.bytes_used, 48);
        assert_eq!(region.peak_bytes_used, 48);
        assert_eq!(region.bytes_reserved, reserved);
        assert_eq!(region.chunks.len(), 1);
        assert_eq!(region.active_chunk, 0);
        assert_eq!(region.chunks[0].cursor(), 48);
        assert_eq!(region.slow_path_count, 0);
    }

    #[test]
    fn region_zero_size_allocation() {
        let mut region = RaRegion::new(64, 128).unwrap();

        let ptr = region.try_alloc(0, 8).unwrap();

        assert_eq!(ptr.as_ptr().addr() % 8, 0);
        assert_eq!(region.bytes_requested, 0);
        assert_eq!(region.bytes_used, 0);
        assert_eq!(region.chunks[0].cursor(), 0);
    }

    #[test]
    fn region_zero_size_all_alignments() {
        let mut region = RaRegion::new(64, 128).unwrap();

        for power in 0..=12 {
            let align = 1usize << power;
            let ptr = region.try_alloc(0, align).unwrap();

            assert_eq!(ptr.as_ptr().addr() % align, 0);
        }

        assert!(region.try_alloc(0, 0).is_some());
        assert_eq!(region.bytes_used, 0);
    }

    #[test]
    fn region_zero_size_at_full_capacity() {
        let mut region = RaRegion::new(64, 64).unwrap();

        region.try_alloc(64, 1).unwrap();

        let ptr = region.try_alloc(0, 4096).unwrap();

        assert_eq!(ptr.as_ptr().addr() % 4096, 0);
        assert_eq!(region.bytes_requested, 64);
        assert_eq!(region.bytes_used, 64);
        assert_eq!(region.chunks.len(), 1);
    }

    #[test]
    fn region_zero_size_invalid_alignment() {
        let mut region = RaRegion::new(64, 128).unwrap();

        assert!(region.try_alloc(0, 3).is_none());
        assert!(region.try_alloc(0, 8192).is_none());

        assert_eq!(region.bytes_used, 0);
        assert_eq!(region.bytes_requested, 0);
    }

    #[test]
    fn region_zero_size_preserves_state() {
        let mut region = RaRegion::new(64, 128).unwrap();

        region.try_alloc(13, 1).unwrap();

        let reserved = region.bytes_reserved;

        for _ in 0..1000 {
            assert!(region.try_alloc(0, 4096).is_some());
        }

        assert_eq!(region.bytes_requested, 13);
        assert_eq!(region.bytes_used, 13);
        assert_eq!(region.peak_bytes_used, 13);
        assert_eq!(region.bytes_reserved, reserved);
        assert_eq!(region.chunks[0].cursor(), 13);
        assert_eq!(region.chunks.len(), 1);
        assert_eq!(region.active_chunk, 0);
        assert_eq!(region.slow_path_count, 0);
    }
}
