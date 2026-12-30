//! 窓を開き、日本語を書く。Ctrl-Q で閉じる。

#![no_std]
#![no_main]

use syscall::AppEvent;

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(_argc: i32, _argv: *const *const u8) -> ! {
    let layer = match syscall::open_window(280, 120, 40, 40, "winjpn") {
        Ok(id) => id,
        Err(_) => syscall::exit(1),
    };
    let _ = syscall::win_write_string(layer, 8, 28, 0xffffff, "日本語の表示");
    let _ = syscall::win_write_string(layer, 8, 48, 0x66ccff, "こんにちは");
    let _ = syscall::win_write_string(layer, 8, 68, 0xffcc66, "漢字とひらがな");
    let _ = syscall::win_write_string(layer, 8, 88, 0x99ff99, "ASCII and 日本語");

    let mut events = [AppEvent::empty(); 1];
    loop {
        if let Ok(count) = syscall::read_event(&mut events) {
            if count > 0 && events[0].kind == syscall::EVENT_QUIT {
                break;
            }
        }
    }
    let _ = syscall::close_window(layer);
    syscall::exit(0);
}
