//! ヒープ。メモリマネージャから連続領域をもらい、Rust の `alloc` が使えるようにする。
//!
//! C++ の `new` に相当する。空きブロックを先頭から探し、足りなければ分割する。
//! 解放したら、隣り合う空きブロックをまとめる。

use crate::interrupt;
use crate::memory;
use core::alloc::{GlobalAlloc, Layout};
use core::arch::asm;
use core::ptr;

/// 本と同じく約 128MiB。QEMU の既定メモリ 128MiB では足りないので、起動時は 512MiB にする。
pub const HEAP_BYTES: usize = 128 * 1024 * 1024;
const PAGE: usize = 4096;
const HEADER_SIZE: usize = 32;

#[repr(C)]
struct Block {
    /// このブロック全体のバイト数。ヘッダを含む。
    size: usize,
    /// 1 なら使用中。
    used: usize,
    next: *mut Block,
    _pad: usize,
}

static mut FIRST: *mut Block = ptr::null_mut();
static mut HEAP_ADDR: u64 = 0;

/// ヒープ用の連続フレームを確保し、最初の空きブロックを作る。
pub fn init() -> Result<u64, &'static str> {
    let frames = HEAP_BYTES / PAGE;
    let addr = memory::allocate(frames)?;
    unsafe {
        let block = addr as *mut Block;
        (*block).size = HEAP_BYTES;
        (*block).used = 0;
        (*block).next = ptr::null_mut();
        (*block)._pad = 0;
        FIRST = block;
        HEAP_ADDR = addr;
    }
    Ok(addr)
}

pub fn heap_range() -> (u64, u64) {
    unsafe { (HEAP_ADDR, HEAP_ADDR + HEAP_BYTES as u64) }
}

struct KernelAlloc;

#[global_allocator]
static ALLOCATOR: KernelAlloc = KernelAlloc;

unsafe impl GlobalAlloc for KernelAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let flags = irq_save();
        let ptr = alloc_inner(layout);
        irq_restore(flags);
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        if ptr.is_null() {
            return;
        }
        let flags = irq_save();
        dealloc_inner(ptr);
        irq_restore(flags);
    }
}

unsafe fn alloc_inner(layout: Layout) -> *mut u8 {
    let align = layout.align().max(8);
    let payload = layout.size().max(1);
    let mut block = FIRST;
    while !block.is_null() {
        if (*block).used == 0 {
            let start = block as usize;
            let payload_addr = align_up(start + HEADER_SIZE, align);
            let end = payload_addr + payload;
            let block_end = start + (*block).size;
            if end <= block_end {
                split_tail(block, end);
                (*block).used = 1;
                return payload_addr as *mut u8;
            }
        }
        block = (*block).next;
    }
    ptr::null_mut()
}

unsafe fn dealloc_inner(ptr: *mut u8) {
    let mut block = FIRST;
    while !block.is_null() {
        let start = block as usize;
        let end = start + (*block).size;
        let addr = ptr as usize;
        if (*block).used == 1 && addr >= start + HEADER_SIZE && addr < end {
            (*block).used = 0;
            coalesce(block);
            return;
        }
        block = (*block).next;
    }
}

/// 余りが十分なら、後ろを新しい空きブロックにする。
unsafe fn split_tail(block: *mut Block, used_end: usize) {
    let start = block as usize;
    let block_end = start + (*block).size;
    let aligned_end = align_up(used_end, 16);
    if aligned_end + HEADER_SIZE + 16 > block_end {
        return;
    }
    let next = aligned_end as *mut Block;
    (*next).size = block_end - aligned_end;
    (*next).used = 0;
    (*next).next = (*block).next;
    (*next)._pad = 0;
    (*block).size = aligned_end - start;
    (*block).next = next;
}

unsafe fn coalesce(block: *mut Block) {
    // 次が空きならつなげる。
    let next = (*block).next;
    if !next.is_null() && (*next).used == 0 {
        (*block).size += (*next).size;
        (*block).next = (*next).next;
    }
    // 前が空きなら、前に吸収させる。
    let mut prev = FIRST;
    if prev == block {
        return;
    }
    while !prev.is_null() && (*prev).next != block {
        prev = (*prev).next;
    }
    if !prev.is_null() && (*prev).used == 0 {
        (*prev).size += (*block).size;
        (*prev).next = (*block).next;
    }
}

fn align_up(value: usize, align: usize) -> usize {
    (value + align - 1) & !(align - 1)
}

fn irq_save() -> u64 {
    let flags: u64;
    unsafe {
        asm!("pushfq", "pop {}", "cli", out(reg) flags, options(nomem, preserves_flags));
    }
    flags
}

fn irq_restore(flags: u64) {
    if flags & 0x200 != 0 {
        interrupt::enable();
    }
}

/// 確保に失敗したときに呼ばれる。安定版の Rust では属性が使えないので、リンカが見る名前で置く。
#[no_mangle]
extern "Rust" fn __rust_alloc_error_handler(_size: usize, _align: usize) -> ! {
    panic!("heap allocation failed");
}
