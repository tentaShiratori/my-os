//! 何もせず、すぐ終わるアプリ。
//!
//! リング3では `hlt` が使えない。終了システムコールで OS へ戻る。

#![no_std]
#![no_main]

/// アプリの入口。終了コード 0 で戻る。
#[no_mangle]
pub extern "sysv64" fn _start(_argc: i32, _argv: *const *const u8) -> ! {
    syscall::exit(0);
}
