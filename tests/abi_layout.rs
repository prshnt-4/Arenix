use region_alloc::{RaConfig, RaMarker, RaRequest, RaStats};
use std::mem::offset_of;
use std::mem::{align_of, size_of};

#[test]
fn config_layout() {
    assert_eq!(size_of::<RaConfig>(), 64);
    assert_eq!(align_of::<RaConfig>(), 8);
}

#[test]
fn request_layout() {
    assert_eq!(size_of::<RaRequest>(), 24);
    assert_eq!(align_of::<RaRequest>(), 8);
}

#[test]
fn marker_layout() {
    assert_eq!(size_of::<RaMarker>(), 128);
    assert_eq!(align_of::<RaMarker>(), 8);
}

#[test]
fn stats_layout() {
    assert_eq!(size_of::<RaStats>(), 64);
    assert_eq!(align_of::<RaStats>(), 8);
}

#[test]
fn config_offsets() {
    assert_eq!(offset_of!(RaConfig, capacity), 0);
    assert_eq!(offset_of!(RaConfig, max_capacity), 8);
    assert_eq!(offset_of!(RaConfig, flags), 16);
    assert_eq!(offset_of!(RaConfig, epochs), 20);
    assert_eq!(offset_of!(RaConfig, reserved0), 24);
    assert_eq!(offset_of!(RaConfig, reserved1), 28);
    assert_eq!(offset_of!(RaConfig, reserved), 32);
}

#[test]
fn request_offsets() {
    assert_eq!(offset_of!(RaRequest, size), 0);
    assert_eq!(offset_of!(RaRequest, align), 8);
    assert_eq!(offset_of!(RaRequest, hint), 16);
    assert_eq!(offset_of!(RaRequest, group), 20);
}

#[test]
fn marker_offsets() {
    assert_eq!(offset_of!(RaMarker, opaque), 0);
}

#[test]
fn stats_offsets() {
    assert_eq!(offset_of!(RaStats, bytes_requested), 0);
    assert_eq!(offset_of!(RaStats, bytes_used), 8);
    assert_eq!(offset_of!(RaStats, bytes_reserved), 16);
    assert_eq!(offset_of!(RaStats, peak_bytes_used), 24);
    assert_eq!(offset_of!(RaStats, slow_path_count), 32);
    assert_eq!(offset_of!(RaStats, chunk_count), 40);
    assert_eq!(offset_of!(RaStats, reserved), 48);
}
