use crate::chunk::Chunk;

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
}
