//! カーネル専用のスタック。UEFI が用意したスタックから切り替える。

use common::{FrameBufferConfig, MemoryMap, VolumeImage};
use core::arch::naked_asm;

const STACK_SIZE: usize = 1024 * 1024;

#[repr(C, align(16))]
struct KernelStack {
    bytes: [u8; STACK_SIZE],
}

static mut KERNEL_STACK: KernelStack = KernelStack {
    bytes: [0; STACK_SIZE],
};

pub fn range() -> (u64, u64) {
    let start = core::ptr::addr_of!(KERNEL_STACK) as u64;
    (start, start + STACK_SIZE as u64)
}

/// 新しいスタックへ移り、本来のカーネル処理を呼ぶ。ここへは戻らない。
#[unsafe(naked)]
pub extern "sysv64" fn switch_and_run(
    _config: *const FrameBufferConfig,
    _memory_map: *const MemoryMap,
    _rsdp: *const u8,
    _volume: *const VolumeImage,
) -> ! {
    naked_asm!(
        "lea rax, [{stack} + {size}]",
        "and rax, -16",
        "mov rsp, rax",
        "call {entry}",
        "ud2",
        stack = sym KERNEL_STACK,
        size = const STACK_SIZE,
        entry = sym crate::kernel_main_new_stack,
    );
}
