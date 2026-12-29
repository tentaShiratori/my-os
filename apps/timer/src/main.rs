//! 引数のミリ秒だけ待ち、終わったら知らせる。
//!
//! 例: `timer 1000`

#![no_std]
#![no_main]

use syscall::{printf, AppEvent};

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> ! {
    let mut timeout_ms = 1000i64;
    if argc >= 2 {
        let ptr = unsafe { *argv.add(1) };
        if let Some(value) = syscall::parse_i64(unsafe { syscall::arg_bytes(ptr) }) {
            timeout_ms = value;
        }
    }
    if timeout_ms < 0 {
        printf(format_args!("timer: milliseconds must be 0 or more\n"));
        syscall::exit(1);
    }

    // 通知値は 0 以外ならよい。期限が来たら同じ値が戻る。
    let actual = match syscall::create_timer(syscall::TIMER_ONESHOT_REL, 1, timeout_ms as u64) {
        Ok(ms) => ms,
        Err(_) => {
            printf(format_args!("timer: cannot create timer\n"));
            syscall::exit(1);
        }
    };
    printf(format_args!("timer: wait {} ms\n", actual));

    let mut events = [AppEvent::empty(); 1];
    loop {
        if let Ok(count) = syscall::read_event(&mut events) {
            if count == 0 {
                continue;
            }
            if events[0].kind == syscall::EVENT_TIMER {
                printf(format_args!("timer: expired\n"));
                syscall::exit(0);
            }
            if events[0].kind == syscall::EVENT_QUIT {
                syscall::exit(0);
            }
        }
    }
}
