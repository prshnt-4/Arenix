use region_alloc::{
    RaConfig, RaRequest, RaStats, ra_alloc, ra_alloc_ex, ra_create, ra_destroy, ra_get_stats,
};
use std::ffi::c_void;
use std::ptr::null;

fn config(capacity: u64, max_capacity: u64) -> RaConfig {
    RaConfig {
        capacity,
        max_capacity,
        flags: 0,
        epochs: 0,
        reserved0: 0,
        reserved1: 0,
        reserved: [0; 4],
    }
}

fn stats(region: *const c_void) -> RaStats {
    let mut result = RaStats {
        bytes_requested: u64::MAX,
        bytes_used: u64::MAX,
        bytes_reserved: u64::MAX,
        peak_bytes_used: u64::MAX,
        slow_path_count: u64::MAX,
        chunk_count: u64::MAX,
        reserved: [u64::MAX; 2],
    };

    unsafe {
        ra_get_stats(region, &mut result);
    }

    result
}

#[test]
fn initial_statistics() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        let s = stats(region);

        assert_eq!(s.bytes_requested, 0);
        assert_eq!(s.bytes_used, 0);
        assert_eq!(s.peak_bytes_used, 0);
        assert_eq!(s.slow_path_count, 0);
        assert_eq!(s.chunk_count, 1);
        assert!(s.bytes_reserved > 0);
        assert_eq!(s.reserved, [0; 2]);

        ra_destroy(region);
    }
}

#[test]
fn basic_allocation_statistics() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        assert!(!ra_alloc(region, 128, 1).is_null());

        let s = stats(region);

        assert_eq!(s.bytes_requested, 128);
        assert_eq!(s.bytes_used, 128);
        assert_eq!(s.peak_bytes_used, 128);
        assert_eq!(s.chunk_count, 1);

        ra_destroy(region);
    }
}

#[test]
fn alignment_padding_statistics() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        assert!(!ra_alloc(region, 3, 1).is_null());
        assert!(!ra_alloc(region, 8, 8).is_null());

        let s = stats(region);

        assert_eq!(s.bytes_requested, 11);
        assert_eq!(s.bytes_used, 16);
        assert_eq!(s.peak_bytes_used, 16);

        ra_destroy(region);
    }
}

#[test]
fn sequential_allocation_statistics() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        for _ in 0..100 {
            assert!(!ra_alloc(region, 32, 1).is_null());
        }

        let s = stats(region);

        assert_eq!(s.bytes_requested, 3200);
        assert_eq!(s.bytes_used, 3200);
        assert_eq!(s.peak_bytes_used, 3200);
        assert_eq!(s.slow_path_count, 0);

        ra_destroy(region);
    }
}

#[test]
fn zero_size_preserves_statistics() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        let before = stats(region);

        assert!(!ra_alloc(region, 0, 4096).is_null());

        let after = stats(region);

        assert_eq!(before.bytes_requested, after.bytes_requested);
        assert_eq!(before.bytes_used, after.bytes_used);
        assert_eq!(before.bytes_reserved, after.bytes_reserved);
        assert_eq!(before.peak_bytes_used, after.peak_bytes_used);
        assert_eq!(before.slow_path_count, after.slow_path_count);
        assert_eq!(before.chunk_count, after.chunk_count);

        ra_destroy(region);
    }
}

#[test]
fn invalid_alignment_preserves_statistics() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        assert!(!ra_alloc(region, 64, 8).is_null());

        let before = stats(region);

        assert!(ra_alloc(region, 128, 7).is_null());

        let after = stats(region);

        assert_eq!(before.bytes_requested, after.bytes_requested);
        assert_eq!(before.bytes_used, after.bytes_used);
        assert_eq!(before.bytes_reserved, after.bytes_reserved);
        assert_eq!(before.peak_bytes_used, after.peak_bytes_used);
        assert_eq!(before.slow_path_count, after.slow_path_count);
        assert_eq!(before.chunk_count, after.chunk_count);

        ra_destroy(region);
    }
}

#[test]
fn failed_capacity_preserves_statistics() {
    let cfg = config(1024, 1024);

    unsafe {
        let region = ra_create(&cfg);
        assert!(!region.is_null());

        assert!(!ra_alloc(region, 1024, 1).is_null());

        let before = stats(region);

        assert!(ra_alloc(region, 1, 1).is_null());

        let after = stats(region);

        assert_eq!(before.bytes_requested, after.bytes_requested);
        assert_eq!(before.bytes_used, after.bytes_used);
        assert_eq!(before.bytes_reserved, after.bytes_reserved);
        assert_eq!(before.peak_bytes_used, after.peak_bytes_used);
        assert_eq!(before.slow_path_count, after.slow_path_count);
        assert_eq!(before.chunk_count, after.chunk_count);

        ra_destroy(region);
    }
}

#[test]
fn dynamic_growth_statistics() {
    let cfg = config(64, 0);

    unsafe {
        let region = ra_create(&cfg);
        assert!(!region.is_null());

        let before = stats(region);

        assert!(!ra_alloc(region, 64, 1).is_null());
        assert!(!ra_alloc(region, 128, 1).is_null());

        let after = stats(region);

        assert_eq!(after.bytes_requested, 192);
        assert_eq!(after.bytes_used, 192);
        assert_eq!(after.peak_bytes_used, 192);
        assert_eq!(after.chunk_count, 2);
        assert_eq!(after.slow_path_count, 1);
        assert!(after.bytes_reserved > before.bytes_reserved);

        ra_destroy(region);
    }
}

#[test]
fn abandoned_tail_statistics() {
    let cfg = config(64, 0);

    unsafe {
        let region = ra_create(&cfg);
        assert!(!region.is_null());

        assert!(!ra_alloc(region, 48, 1).is_null());
        assert!(!ra_alloc(region, 32, 1).is_null());

        let s = stats(region);

        assert_eq!(s.bytes_requested, 80);
        assert_eq!(s.bytes_used, 96);
        assert_eq!(s.peak_bytes_used, 96);
        assert_eq!(s.chunk_count, 2);
        assert_eq!(s.slow_path_count, 1);

        ra_destroy(region);
    }
}

#[test]
fn allocation_ex_statistics() {
    let req = RaRequest {
        size: 256,
        align: 64,
        hint: 0,
        group: 0,
    };

    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        assert!(!ra_alloc_ex(region, &req).is_null());

        let s = stats(region);

        assert_eq!(s.bytes_requested, 256);
        assert_eq!(s.bytes_used, 256);
        assert_eq!(s.peak_bytes_used, 256);

        ra_destroy(region);
    }
}

#[test]
fn peak_usage_is_monotonic() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        let mut previous_peak = 0;

        for _ in 0..100 {
            assert!(!ra_alloc(region, 128, 16).is_null());

            let s = stats(region);

            assert!(s.peak_bytes_used >= previous_peak);
            assert!(s.peak_bytes_used >= s.bytes_used);

            previous_peak = s.peak_bytes_used;
        }

        ra_destroy(region);
    }
}

#[test]
fn reserved_fields_are_zero() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        assert!(!ra_alloc(region, 1024, 64).is_null());

        let s = stats(region);

        assert_eq!(s.reserved, [0; 2]);

        ra_destroy(region);
    }
}

#[test]
fn repeated_statistics_reads() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        assert!(!ra_alloc(region, 256, 16).is_null());

        let before = stats(region);

        for _ in 0..1000 {
            let after = stats(region);

            assert_eq!(before.bytes_requested, after.bytes_requested);
            assert_eq!(before.bytes_used, after.bytes_used);
            assert_eq!(before.bytes_reserved, after.bytes_reserved);
            assert_eq!(before.peak_bytes_used, after.peak_bytes_used);
            assert_eq!(before.slow_path_count, after.slow_path_count);
            assert_eq!(before.chunk_count, after.chunk_count);
            assert_eq!(before.reserved, after.reserved);
        }

        ra_destroy(region);
    }
}

#[test]
fn independent_region_statistics() {
    unsafe {
        let first = ra_create(null());
        let second = ra_create(null());

        assert!(!first.is_null());
        assert!(!second.is_null());

        assert!(!ra_alloc(first, 128, 1).is_null());
        assert!(!ra_alloc(second, 512, 1).is_null());

        let a = stats(first);
        let b = stats(second);

        assert_eq!(a.bytes_requested, 128);
        assert_eq!(b.bytes_requested, 512);
        assert_eq!(a.bytes_used, 128);
        assert_eq!(b.bytes_used, 512);

        ra_destroy(first);
        ra_destroy(second);
    }
}

#[test]
fn reserved_memory_includes_metadata() {
    let cfg = config(4096, 0);

    unsafe {
        let region = ra_create(&cfg);
        assert!(!region.is_null());

        let s = stats(region);

        assert!(s.bytes_reserved > 4096);

        ra_destroy(region);
    }
}
