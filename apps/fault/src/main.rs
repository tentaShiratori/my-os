//! わざと例外を起こすアプリ。
//!
//! - 引数なし、または `hlt`: 特権命令
//! - `wr_kernel`: 番地 0x100 へ書く
//! - `wr_app`: アプリ側の、まだ無い番地へ書く
//! - `zero`: 0 で割る
//!
//! アプリの例外では OS は止まらず、終了コード 139 で戻る。

#![no_std]
#![no_main]

use core::arch::asm;

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> ! {
    let mut kind = b"hlt".as_slice();
    if argc >= 2 {
        let ptr = unsafe { *argv.add(1) };
        kind = unsafe { syscall::arg_bytes(ptr) };
    }
    if kind == b"wr_kernel" {
        unsafe {
            core::ptr::write_volatile(0x100 as *mut u8, 1);
        }
    } else if kind == b"wr_app" {
        unsafe {
            core::ptr::write_volatile(0xffff_8000_ffff_0000 as *mut u8, 1);
        }
    } else if kind == b"zero" {
        unsafe {
            asm!(
                "mov rax, 1",
                "xor rdx, rdx",
                "xor rcx, rcx",
                "div rcx",
                out("rax") _,
                out("rdx") _,
                out("rcx") _,
                options(nostack),
            );
        }
    } else {
        unsafe {
            asm!("hlt", options(nomem, nostack));
        }
    }
    syscall::exit(0);
}
