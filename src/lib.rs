mod chunk;
mod region;

use std::ffi::c_char;

#[repr(C)]
pub struct RaConfig {
    pub capacity: u64,
    pub max_capacity: u64,
    pub flags: u32,
    pub epochs: u32,
    pub reserved0: u32,
    pub reserved1: u32,
    pub reserved: [u64; 4],
}

#[repr(C)]
pub struct RaRequest {
    pub size: u64,
    pub align: u64,
    pub hint: u32,
    pub group: u32,
}

#[repr(C)]
pub struct RaMarker {
    pub opaque: [u64; 16],
}

#[repr(C)]
pub struct RaStats {
    pub bytes_requested: u64,
    pub bytes_used: u64,
    pub bytes_reserved: u64,
    pub peak_bytes_used: u64,
    pub slow_path_count: u64,
    pub chunk_count: u64,
    pub reserved: [u64; 2],
}

#[unsafe(no_mangle)]
pub extern "C" fn ra_name() -> *const c_char {
    c"Arenix".as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn ra_api_version() -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn ra_capabilities() -> u32 {
    0
}
