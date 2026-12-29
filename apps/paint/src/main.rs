//! 左ボタンを押しているあいだ、マウスの軌跡に黒い線を引く。

#![no_std]
#![no_main]

use syscall::AppEvent;

const WIDTH: u64 = 200;
const HEIGHT: u64 = 130;

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(_argc: i32, _argv: *const *const u8) -> ! {
    let layer = match syscall::open_window(WIDTH, HEIGHT, 60, 50, "paint") {
        Ok(id) => id,
        Err(_) => syscall::exit(1),
    };
    let _ = syscall::win_fill(layer, 4, 24, WIDTH - 8, HEIGHT - 28, 0xffffff);

    let mut drawing = false;
    let mut prev_x = 0i32;
    let mut prev_y = 0i32;
    let mut events = [AppEvent::empty(); 1];
    loop {
        let Ok(count) = syscall::read_event(&mut events) else {
            continue;
        };
        if count == 0 {
            continue;
        }
        let event = events[0];
        if event.kind == syscall::EVENT_QUIT {
            break;
        }
        if event.kind == syscall::EVENT_MOUSE_BUTTON && event.arg3 == 0 {
            // 左ボタン。押したら描き始め、離したら止める。
            drawing = event.arg2 == 1;
            prev_x = event.arg0 as i32;
            prev_y = event.arg1 as i32;
        }
        if event.kind == syscall::EVENT_MOUSE_MOVE && drawing {
            let x = event.arg0 as i32;
            let y = event.arg1 as i32;
            let _ = syscall::win_draw_line(
                layer,
                prev_x as u64,
                prev_y as u64,
                x as u64,
                y as u64,
                0x000000,
            );
            prev_x = x;
            prev_y = y;
        }
    }
    let _ = syscall::close_window(layer);
    syscall::exit(0);
}
