use region_alloc::{RaConfig, RaRequest, ra_alloc, ra_alloc_ex, ra_create, ra_destroy};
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

#[test]
fn basic_allocation() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        let ptr = ra_alloc(region, 128, 8);
        assert!(!ptr.is_null());

        ra_destroy(region);
    }
}

#[test]
fn all_supported_alignments() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        for exponent in 0..=12 {
            let align = 1usize << exponent;
            let ptr = ra_alloc(region, 37, align);

            assert!(!ptr.is_null());
            assert_eq!(ptr as usize % align, 0);
        }

        ra_destroy(region);
    }
}

#[test]
fn zero_alignment() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        assert!(!ra_alloc(region, 64, 0).is_null());

        ra_destroy(region);
    }
}

#[test]
fn invalid_alignments() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        for align in [3, 5, 7, 15, 4095, 4097, 8192, usize::MAX] {
            assert!(ra_alloc(region, 64, align).is_null());
        }

        assert!(!ra_alloc(region, 64, 8).is_null());

        ra_destroy(region);
    }
}

#[test]
fn zero_size_allocation() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        for exponent in 0..=12 {
            let align = 1usize << exponent;
            let ptr = ra_alloc(region, 0, align);

            assert!(!ptr.is_null());
            assert_eq!(ptr as usize % align, 0);
        }

        ra_destroy(region);
    }
}

#[test]
fn impossible_size() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        assert!(ra_alloc(region, usize::MAX, 8).is_null());
        assert!(ra_alloc(region, usize::MAX - 4096, 64).is_null());

        assert!(!ra_alloc(region, 128, 8).is_null());

        ra_destroy(region);
    }
}

#[test]
fn memory_read_write() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        let ptr = ra_alloc(region, 256, 16).cast::<u8>();
        assert!(!ptr.is_null());

        for i in 0..256 {
            ptr.add(i).write(i as u8);
        }

        for i in 0..256 {
            assert_eq!(ptr.add(i).read(), i as u8);
        }

        ra_destroy(region);
    }
}

#[test]
fn allocations_do_not_overlap() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        let first = ra_alloc(region, 128, 16);
        let second = ra_alloc(region, 256, 32);

        assert!(!first.is_null());
        assert!(!second.is_null());

        let a = first as usize;
        let b = second as usize;

        assert!(a + 128 <= b || b + 256 <= a);

        ra_destroy(region);
    }
}

#[test]
fn dynamic_growth_preserves_memory() {
    let cfg = config(64, 0);

    unsafe {
        let region = ra_create(&cfg);
        assert!(!region.is_null());

        let first = ra_alloc(region, 64, 8).cast::<u8>();
        assert!(!first.is_null());

        first.write_bytes(42, 64);

        let second = ra_alloc(region, 4096, 64).cast::<u8>();
        assert!(!second.is_null());

        second.write_bytes(99, 4096);

        for i in 0..64 {
            assert_eq!(first.add(i).read(), 42);
        }

        for i in 0..4096 {
            assert_eq!(second.add(i).read(), 99);
        }

        ra_destroy(region);
    }
}

#[test]
fn large_allocation() {
    let cfg = config(64 * 1024, 0);

    unsafe {
        let region = ra_create(&cfg);
        assert!(!region.is_null());

        let size = 8 * 1024 * 1024;
        let ptr = ra_alloc(region, size, 4096).cast::<u8>();

        assert!(!ptr.is_null());
        assert_eq!(ptr as usize % 4096, 0);

        ptr.write(11);
        ptr.add(size - 1).write(22);

        assert_eq!(ptr.read(), 11);
        assert_eq!(ptr.add(size - 1).read(), 22);

        ra_destroy(region);
    }
}

#[test]
fn max_capacity_enforcement() {
    let cfg = config(1024, 2048);

    unsafe {
        let region = ra_create(&cfg);
        assert!(!region.is_null());

        assert!(!ra_alloc(region, 1024, 1).is_null());
        assert!(!ra_alloc(region, 1024, 1).is_null());
        assert!(ra_alloc(region, 1, 1).is_null());

        ra_destroy(region);
    }
}

#[test]
fn allocation_ex_basic() {
    let req = RaRequest {
        size: 128,
        align: 64,
        hint: 0,
        group: 0,
    };

    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        let ptr = ra_alloc_ex(region, &req);

        assert!(!ptr.is_null());
        assert_eq!(ptr as usize % 64, 0);

        ra_destroy(region);
    }
}

#[test]
fn allocation_ex_all_hints() {
    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        for hint in [0, 1, 2, 99, u32::MAX] {
            let req = RaRequest {
                size: 128,
                align: 32,
                hint,
                group: 10,
            };

            let ptr = ra_alloc_ex(region, &req);

            assert!(!ptr.is_null());
            assert_eq!(ptr as usize % 32, 0);
        }

        ra_destroy(region);
    }
}

#[test]
fn allocation_ex_invalid_alignment() {
    let req = RaRequest {
        size: 128,
        align: 7,
        hint: 0,
        group: 0,
    };

    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        assert!(ra_alloc_ex(region, &req).is_null());

        ra_destroy(region);
    }
}

#[test]
fn allocation_ex_zero_size() {
    let req = RaRequest {
        size: 0,
        align: 4096,
        hint: 0,
        group: 0,
    };

    unsafe {
        let region = ra_create(null());
        assert!(!region.is_null());

        let ptr = ra_alloc_ex(region, &req);

        assert!(!ptr.is_null());
        assert_eq!(ptr as usize % 4096, 0);

        ra_destroy(region);
    }
}
