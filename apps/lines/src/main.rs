//! 半径 90 の線を、5度おきに2組引く。
//!
//! 角度に合わせて、赤から黄、緑、水色、青、赤紫へ色を変える。

#![no_std]
#![no_main]

use syscall::AppEvent;

const WIDTH: u64 = 200;
const HEIGHT: u64 = 130;

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(_argc: i32, _argv: *const *const u8) -> ! {
    let layer = match syscall::open_window(WIDTH, HEIGHT, 60, 50, "lines") {
        Ok(id) => id,
        Err(_) => syscall::exit(1),
    };
    let draw = layer | syscall::LAYER_NO_REDRAW;
    let _ = syscall::win_fill(draw, 4, 24, WIDTH - 8, HEIGHT - 28, 0x000000);

    let mut deg = 0i32;
    while deg <= 90 {
        draw_pair(draw, deg, 30, 100);
        draw_pair(draw, deg + 90, 160, 100);
        deg += 5;
    }
    let _ = syscall::win_redraw(layer);

    wait_quit();
    let _ = syscall::close_window(layer);
    syscall::exit(0);
}

fn draw_pair(layer: u64, deg: i32, cx: i32, cy: i32) {
    let rad = (deg as f64) * core::f64::consts::PI / 180.0;
    let dx = (libm::cos(rad) * 90.0) as i32;
    let dy = (libm::sin(rad) * 90.0) as i32;
    let color = angle_color(deg);
    let _ = syscall::win_draw_line(
        layer,
        (cx - dx) as u64,
        (cy - dy) as u64,
        (cx + dx) as u64,
        (cy + dy) as u64,
        color,
    );
}

/// 0〜180度を、赤から赤紫へ変える。
fn angle_color(deg: i32) -> u32 {
    let t = if deg < 0 { 0 } else if deg > 180 { 180 } else { deg };
    let step = t / 30;
    let local = (t % 30) * 255 / 30;
    match step {
        0 => rgb(255, local, 0),
        1 => rgb(255 - local, 255, 0),
        2 => rgb(0, 255, local),
        3 => rgb(0, 255 - local, 255),
        4 => rgb(local, 0, 255),
        _ => rgb(255, 0, 255 - local),
    }
}

fn rgb(r: i32, g: i32, b: i32) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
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
