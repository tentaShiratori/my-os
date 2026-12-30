//! 3MiB の配列を持つアプリ。
//!
//! ページが足りているかを確かめる。引数の整数で終了する。

#![no_std]
#![no_main]

/// 3MiB。読み込み時に、この分のページが要る。
static mut DATA: [u8; 3 * 1024 * 1024] = [0; 3 * 1024 * 1024];

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> ! {
    // 配列の端を触り、本当に載っていることを確かめる。
    unsafe {
        DATA[0] = 1;
        DATA[3 * 1024 * 1024 - 1] = 2;
    }
    let mut code = 0i32;
    if argc >= 2 {
        let ptr = unsafe { *argv.add(1) };
        if let Some(value) = syscall::parse_i64(unsafe { syscall::arg_bytes(ptr) }) {
            code = value as i32;
        }
    }
    syscall::exit(code);
}
