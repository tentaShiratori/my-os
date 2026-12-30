//! 黒い窓に、黄色い点を散らす。
//!
//! 引数で個数を変えられる。既定は 100。

#![no_std]
#![no_main]

use syscall::AppEvent;

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(argc: i32, argv: *const *const u8) -> ! {
    let mut count = 100i64;
    if argc >= 2 {
        let ptr = unsafe { *argv.add(1) };
        if let Some(value) = syscall::parse_i64(unsafe { syscall::arg_bytes(ptr) }) {
            count = value;
        }
    }
    if count < 0 {
        count = 0;
    }

    let layer = match syscall::open_window(100, 100, 40, 40, "stars") {
        Ok(id) => id,
        Err(_) => syscall::exit(1),
    };
    let draw = layer | syscall::LAYER_NO_REDRAW;
    let _ = syscall::win_fill(draw, 4, 24, 92, 72, 0x000000);

    let mut seed = 1u32;
    let mut i = 0i64;
    while i < count {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let x = 6 + (seed % 84) as u64;
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let y = 26 + (seed % 64) as u64;
        let _ = syscall::win_fill(draw, x, y, 2, 2, 0xfff100);
        i += 1;
    }
    let _ = syscall::win_redraw(layer);

    wait_quit();
    let _ = syscall::close_window(layer);
    syscall::exit(0);
}

fn wait_quit() {
    let mut events = [AppEvent {
        kind: 0,
        arg0: 0,
        arg1: 0,
        arg2: 0,
    }; 1];
    loop {
        if let Ok(count) = syscall::read_event(&mut events) {
            if count > 0 && events[0].kind == syscall::EVENT_QUIT {
                return;
            }
        }
    }
}
