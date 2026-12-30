//! 窓を開き、色の違う3行を書く。Ctrl-Q で閉じる。

#![no_std]
#![no_main]

use syscall::AppEvent;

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

    let mut events = [AppEvent {
        kind: 0,
        arg0: 0,
        arg1: 0,
        arg2: 0,
    }; 1];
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
