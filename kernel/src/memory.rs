//! 物理メモリを 4KiB 単位で管理する。空きはビットマップで覚え、先頭から探す。

use crate::memory_map;
use core::ptr::addr_of_mut;

const PAGE_SIZE: u64 = 4096;
/// 最大 4GiB 分。1ビットが 4KiB の1フレーム。
const MAX_FRAMES: usize = 4 * 1024 * 1024 * 1024 / 4096;
const MAP_BYTES: usize = MAX_FRAMES / 8;

static mut BITMAP: [u8; MAP_BYTES] = [0xff; MAP_BYTES];
static mut FRAME_COUNT: usize = 0;

/// メモリマップを見て、使えるフレームだけを空きにする。
pub fn init() {
    unsafe {
        BITMAP = [0xff; MAP_BYTES];
        FRAME_COUNT = 0;
    }

    let mut max_end = 0u64;
    let mut i = 0;
    while i < memory_map::descriptor_count() {
        if let Some(desc) = memory_map::descriptor(i) {
            let end = desc.physical_start + desc.number_of_pages * PAGE_SIZE;
            // 使えるメモリの終わりを総量にする。4GiB 付近の MMIO は数に入れない。
            if memory_map::is_available(desc.type_) {
                if end > max_end {
                    max_end = end;
                }
                mark_range(desc.physical_start, end, false);
            }
        }
        i += 1;
    }

    let frames = ((max_end + PAGE_SIZE - 1) / PAGE_SIZE) as usize;
    unsafe {
        FRAME_COUNT = core::cmp::min(frames, MAX_FRAMES);
    }
}

/// 使い続ける領域を、割り当て済みにする。
pub fn reserve(start: u64, end: u64) {
    if end <= start {
        return;
    }
    mark_range(start, end, true);
}

pub fn allocate(num_frames: usize) -> Result<u64, &'static str> {
    if num_frames == 0 {
        return Err("allocate 0 frames");
    }

    let frame_count = unsafe { FRAME_COUNT };
    let mut start = 0usize;
    while start + num_frames <= frame_count {
        let mut i = 0;
        while i < num_frames {
            if get_bit(start + i) {
                break;
            }
            i += 1;
        }
        if i == num_frames {
            mark_frames(start, num_frames, true);
            return Ok((start as u64) * PAGE_SIZE);
        }
        start += i + 1;
    }
    Err("no enough memory")
}

pub fn free(start_addr: u64, num_frames: usize) {
    let start = (start_addr / PAGE_SIZE) as usize;
    mark_frames(start, num_frames, false);
}

pub fn bitmap_range() -> (u64, u64) {
    let start = addr_of_mut!(BITMAP) as u64;
    (start, start + MAP_BYTES as u64)
}

/// 管理しているフレームの総数。
pub fn total_frames() -> usize {
    unsafe { FRAME_COUNT }
}

/// 割り当て済みのフレーム数。
pub fn allocated_frames() -> usize {
    total_frames().saturating_sub(available_frames())
}

pub fn available_frames() -> usize {
    let frame_count = unsafe { FRAME_COUNT };
    let mut free = 0;
    let mut i = 0;
    while i < frame_count {
        if !get_bit(i) {
            free += 1;
        }
        i += 1;
    }
    free
}

fn mark_range(start: u64, end: u64, allocated: bool) {
    let first = (start / PAGE_SIZE) as usize;
    let last = ((end + PAGE_SIZE - 1) / PAGE_SIZE) as usize;
    if last > first {
        mark_frames(first, last - first, allocated);
    }
}

fn mark_frames(start: usize, count: usize, allocated: bool) {
    let mut i = 0;
    while i < count {
        set_bit(start + i, allocated);
        i += 1;
    }
}

fn get_bit(frame: usize) -> bool {
    if frame >= MAX_FRAMES {
        return true;
    }
    unsafe {
        let byte = BITMAP[frame / 8];
        byte & (1 << (frame % 8)) != 0
    }
}

fn set_bit(frame: usize, allocated: bool) {
    if frame >= MAX_FRAMES {
        return;
    }
    unsafe {
        let bitmap = &mut *addr_of_mut!(BITMAP);
        if allocated {
            bitmap[frame / 8] |= 1 << (frame % 8);
        } else {
            bitmap[frame / 8] &= !(1 << (frame % 8));
        }
    }
}
