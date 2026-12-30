//! 割り込みを待ち、また待つだけのアプリ。
//!
//! 標準ライブラリは使わない。戻り値は無く、自分では終わらない。

#![no_std]
#![no_main]

use core::arch::asm;
use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        unsafe {
            asm!("hlt", options(nomem, nostack));
        }
    }
}

/// アプリの入口。カーネルがここを呼ぶ。
#[no_mangle]
pub extern "sysv64" fn _start(_argc: i32, _argv: *const *const u8) -> i32 {
    loop {
        unsafe {
            asm!("hlt", options(nomem, nostack));
        }
    }
}
