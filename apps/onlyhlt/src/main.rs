//! 何もしないで待ち続けるアプリ。
//!
//! リング3では `hlt` が使えない。実行すると一般保護例外になる。
//! ここでは、ただ繰り返すだけにする。

#![no_std]
#![no_main]

use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

/// アプリの入口。カーネルがここを呼ぶ。
#[no_mangle]
pub extern "sysv64" fn _start(_argc: i32, _argv: *const *const u8) -> i32 {
    loop {}
}
