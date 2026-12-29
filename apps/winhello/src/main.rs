//! 窓を開き、色の違う3行を書いて終わるアプリ。

#![no_std]
#![no_main]

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(_argc: i32, _argv: *const *const u8) -> ! {
    let layer = match syscall::open_window(200, 100, 10, 10, "winhello") {
        Ok(id) => id,
        Err(_) => syscall::exit(1),
    };
    let _ = syscall::win_write_string(layer, 7, 24, 0xff0000, "hello world!");
    let _ = syscall::win_write_string(layer, 24, 40, 0x00ff00, "hello world!");
    let _ = syscall::win_write_string(layer, 40, 56, 0x0000ff, "hello world!");
    syscall::exit(0);
}
