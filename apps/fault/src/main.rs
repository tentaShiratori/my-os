//! わざとカーネルの番地を読むアプリ。
//!
//! リング3から、user ビットの無いページを読むとページフォルトになる。
//! 例外ハンドラが、止まった場所を画面へ出す。

#![no_std]
#![no_main]

use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

/// アプリの入口。低い番地はカーネル側なので、ここで例外になる。
#[no_mangle]
pub extern "sysv64" fn _start(_argc: i32, _argv: *const *const u8) -> i32 {
    unsafe {
        let _ = core::ptr::read_volatile(0x1000 as *const u8);
    }
    loop {}
}
