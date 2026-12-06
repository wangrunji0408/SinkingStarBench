// Recyclable guest buffers. Headers, free-list heads and counters all live in
// the snapshotted guest heap. The immutable control address is process-local.
use super::*;
use std::mem::size_of;

#[unsafe(no_mangle)]
static mut star_heap_ctl: usize = 0;
#[unsafe(no_mangle)]
static mut star_frame_heap: usize = 0;
// Four words before each managed payload: ownership tag, capacity, requested
// size, and next free block. Boot allocations have no headers and stay pinned.
const HEADER: usize = 32;
#[repr(C)]
struct Pool {
    bins: [usize; 64],
    live: usize,
    peak: usize,
    reused: u64,
    hits: u64,
    frees: u64,
    scratch: [usize; 16],
    temp_buffer: usize,
    temp_frames: u64,
}
pub unsafe fn enabled() -> bool {
    star_heap_ctl != 0
}
const TEMP_BYTES: usize = 1024 * 1024;
// Layout used by the r68307 temporary allocator at 0x140001000. Native
// nested scopes can rewind their own marks within this outer frame scope.
pub unsafe fn finish_frame() {
    if star_frame_heap == 0 {
        return;
    }
    let h = &mut *pool();
    // Native overflow blocks link at +0x50. Their 32-byte header contains
    // next, allocator function, allocator context, and buffer capacity.
    let mut overflow = h.scratch[0x50 / 8];
    while overflow != 0 {
        let next = get::<usize>(overflow);
        release(overflow);
        overflow = next;
    }
    let h = &mut *pool();
    h.scratch[0] = h.temp_buffer;
    h.scratch[1] = TEMP_BYTES;
    h.scratch[2] = 0;
    h.scratch[0x50 / 8] = 0;
    h.scratch[0x68 / 8] = 0;
    h.temp_frames += 1;
}
pub unsafe fn start(frame_scratch: bool) {
    star_heap_ctl = init::bump(size_of::<Pool>());
    let h = &mut *pool();
    if !frame_scratch {
        return;
    }
    star_frame_heap = 1;
    h.temp_buffer = init::bump(TEMP_BYTES);
    h.scratch[0] = h.temp_buffer;
    h.scratch[1] = TEMP_BYTES;
    let arena = h.scratch.as_mut_ptr() as usize;
    for ctx in [0x100000, layout::GAME_CONTEXT] {
        put(ctx + 0x40, arena);
    }
}
unsafe fn pool() -> *mut Pool {
    star_heap_ctl as *mut Pool
}
fn bin(cap: usize) -> usize {
    cap.ilog2() as usize
}
unsafe fn owned(p: usize) -> bool {
    p >= star_heap_ctl + size_of::<Pool>() + (star_frame_heap * TEMP_BYTES) + HEADER
        && p < *guest_cursor
        && p % 16 == 0
        && get::<usize>(p - HEADER) == p
}
pub unsafe fn take(n: usize) -> usize {
    let size = n.max(1).checked_add(15).unwrap() & !15;
    let h = &mut *pool();
    let mut link = &mut h.bins[bin(size)] as *mut usize;
    let mut p = 0;
    // Bound lookup even for a long list of differently sized buffers.
    for _ in 0..16 {
        let q = *link;
        if q == 0 {
            break;
        }
        if get::<usize>(q - 24) >= size {
            *link = get(q - 8);
            p = q;
            break;
        }
        link = (q - 8) as *mut usize;
    }
    if p == 0 {
        p = init::bump(size.checked_add(HEADER).unwrap()) + HEADER;
        put(p - 24, size);
    } else {
        std::ptr::write_bytes(p as *mut u8, 0, size);
        h.reused += size as u64;
        h.hits += 1;
    }
    put(p - HEADER, p);
    put(p - 16, n);
    h.live += n;
    h.peak = h.peak.max(h.live);
    p
}
pub unsafe fn release(p: usize) {
    if !enabled() || !owned(p) {
        return;
    }
    let h = &mut *pool();
    let head = &mut h.bins[bin(get(p - 24))];
    h.live -= get::<usize>(p - 16);
    h.frees += 1;
    put(p - HEADER, 0usize);
    put(p - 8, *head);
    *head = p;
}

#[unsafe(no_mangle)]
unsafe extern "win64" fn star_guest_alloc(
    mode: usize,
    size: usize,
    old_size: usize,
    old: usize,
) -> usize {
    if mode == 2 {
        release(old);
        return 0;
    }
    assert!(mode <= 1);
    if mode == 1 && owned(old) && size <= get::<usize>(old - 24) {
        let n = get::<usize>(old - 16);
        if size > n {
            std::ptr::write_bytes((old + n) as *mut u8, 0, size - n);
        }
        let h = &mut *pool();
        h.live = h.live - n + size;
        h.peak = h.peak.max(h.live);
        put(old - 16, size);
        return old;
    }
    let p = take(size);
    if mode == 1 && old != 0 {
        std::ptr::copy_nonoverlapping(old as *const u8, p as *mut u8, old_size.min(size));
        release(old);
    }
    p
}

#[allow(dead_code)]
pub unsafe fn report() -> serde_json::Value {
    let base = base_heap as usize;
    let high = *guest_cursor - base;
    if !enabled() {
        return serde_json::json!({"arena_high_water_bytes":high});
    }
    let h = &*pool();
    let boot = star_heap_ctl - base;
    serde_json::json!({
        "arena_reserved_bytes": heap_end - base,
        "arena_high_water_bytes": high,
        "boot_bytes": boot,
        "temporary_capacity_bytes": star_frame_heap * TEMP_BYTES,
        "temporary_peak_bytes": h.scratch[3],
        "temporary_frames_reset": h.temp_frames,
        "live_payload_bytes": boot + h.live,
        "peak_live_payload_bytes": boot + h.peak,
        "reused_bytes": h.reused,
        "free_list_hits": h.hits,
        "releases": h.frees,
    })
}
