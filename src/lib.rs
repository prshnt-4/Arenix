mod chunk;
mod region;

use region::RaRegion;
use std::alloc::{Layout, alloc, dealloc};
use std::ffi::{c_char, c_void};
use std::ptr::null_mut;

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

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ra_create(cfg: *const RaConfig) -> *mut c_void {
    let (capacity, max_capacity) = if cfg.is_null() {
        (0, 0)
    } else {
        let cfg = unsafe { &*cfg };

        let Ok(capacity) = usize::try_from(cfg.capacity) else {
            return null_mut();
        };

        let Ok(max_capacity) = usize::try_from(cfg.max_capacity) else {
            return null_mut();
        };

        (capacity, max_capacity)
    };

    let Some(region) = RaRegion::new(capacity, max_capacity) else {
        return null_mut();
    };

    let layout = Layout::new::<RaRegion>();

    let ptr = unsafe { alloc(layout) }.cast::<RaRegion>();

    if ptr.is_null() {
        return null_mut();
    }

    unsafe {
        ptr.write(region);
    }

    ptr.cast::<c_void>()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ra_destroy(r: *mut c_void) {
    if r.is_null() {
        return;
    }

    let ptr = r.cast::<RaRegion>();

    unsafe {
        ptr.drop_in_place();
        dealloc(ptr.cast::<u8>(), Layout::new::<RaRegion>());
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ra_alloc(r: *mut c_void, size: usize, align: usize) -> *mut c_void {
    if r.is_null() {
        return null_mut();
    }

    let region = unsafe { &mut *r.cast::<RaRegion>() };

    match region.try_alloc(size, align) {
        Some(ptr) => ptr.as_ptr().cast::<c_void>(),
        None => null_mut(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ra_alloc_ex(r: *mut c_void, req: *const RaRequest) -> *mut c_void {
    if r.is_null() || req.is_null() {
        return null_mut();
    }

    let req = unsafe { &*req };

    let Ok(size) = usize::try_from(req.size) else {
        return null_mut();
    };

    let Ok(align) = usize::try_from(req.align) else {
        return null_mut();
    };

    unsafe { ra_alloc(r, size, align) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ra_get_stats(r: *const c_void, out: *mut RaStats) {
    if r.is_null() || out.is_null() {
        return;
    }

    let region = unsafe { &*r.cast::<RaRegion>() };

    let stats = region.get_stats();

    unsafe {
        out.write(stats);
    }
}
