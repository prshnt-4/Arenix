use region_alloc::{RaConfig, ra_create, ra_destroy};
use std::ptr::{null, null_mut};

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
fn create_null_config() {
    unsafe {
        let region = ra_create(null());

        assert!(!region.is_null());

        ra_destroy(region);
    }
}

#[test]
fn create_zero_config() {
    let cfg = config(0, 0);

    unsafe {
        let region = ra_create(&cfg);

        assert!(!region.is_null());

        ra_destroy(region);
    }
}

#[test]
fn create_custom_capacity() {
    let cfg = config(4096, 8192);

    unsafe {
        let region = ra_create(&cfg);

        assert!(!region.is_null());

        ra_destroy(region);
    }
}

#[test]
fn reject_invalid_capacity() {
    let cfg = config(8192, 4096);

    unsafe {
        assert!(ra_create(&cfg).is_null());
    }
}

#[test]
fn reject_impossible_capacity() {
    let cfg = config(u64::MAX, 0);

    unsafe {
        assert!(ra_create(&cfg).is_null());
    }
}

#[test]
fn destroy_null_region() {
    unsafe {
        ra_destroy(null_mut());
    }
}

#[test]
fn ignore_unknown_flags() {
    let mut cfg = config(4096, 0);

    cfg.flags = u32::MAX;

    unsafe {
        let region = ra_create(&cfg);

        assert!(!region.is_null());

        ra_destroy(region);
    }
}

#[test]
fn repeated_create_destroy() {
    let cfg = config(4096, 0);

    unsafe {
        for _ in 0..1000 {
            let region = ra_create(&cfg);

            assert!(!region.is_null());

            ra_destroy(region);
        }
    }
}

#[test]
fn multiple_independent_regions() {
    let cfg = config(4096, 0);

    unsafe {
        let first = ra_create(&cfg);
        let second = ra_create(&cfg);

        assert!(!first.is_null());
        assert!(!second.is_null());
        assert_ne!(first, second);

        ra_destroy(first);
        ra_destroy(second);
    }
}

#[test]
fn default_capacity_with_small_limit() {
    let cfg = config(0, 4096);

    unsafe {
        let region = ra_create(&cfg);

        assert!(!region.is_null());

        ra_destroy(region);
    }
}
