//! 白い窓の中で、黒い目がマウスの方向を見る。
//!
//! 目は 10×10。窓の中心から、最大でも決めた距離までしか動かない。

#![no_std]
#![no_main]

use syscall::AppEvent;

const WIDTH: i32 = 100;
const HEIGHT: i32 = 100;
const EYE: i32 = 10;
/// 中心から目が動ける最大の距離。
const MAX_MOVE: i32 = 20;

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(_argc: i32, _argv: *const *const u8) -> ! {
    let layer = match syscall::open_window(WIDTH as u64, HEIGHT as u64, 40, 80, "eye") {
        Ok(id) => id,
        Err(_) => syscall::exit(1),
    };
    draw_eye(layer, 0, 0);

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
        if event.kind == syscall::EVENT_MOUSE_MOVE {
            let (dx, dy) = look_at(event.arg0 as i32, event.arg1 as i32);
            draw_eye(layer, dx, dy);
        }
    }
    let _ = syscall::close_window(layer);
    syscall::exit(0);
}

/// 窓の左上から見たマウス位置から、目のずれを決める。
fn look_at(mouse_x: i32, mouse_y: i32) -> (i32, i32) {
    let mut dx = mouse_x - WIDTH / 2;
    let mut dy = mouse_y - HEIGHT / 2;
    if dx > MAX_MOVE {
        dx = MAX_MOVE;
    }
    if dx < -MAX_MOVE {
        dx = -MAX_MOVE;
    }
    if dy > MAX_MOVE {
        dy = MAX_MOVE;
    }
    if dy < -MAX_MOVE {
        dy = -MAX_MOVE;
    }
    (dx, dy)
}

fn draw_eye(layer: u64, dx: i32, dy: i32) {
    let draw = layer | syscall::LAYER_NO_REDRAW;
    let _ = syscall::win_fill(draw, 4, 24, 92, 72, 0xffffff);
    let x = WIDTH / 2 - EYE / 2 + dx;
    let y = HEIGHT / 2 - EYE / 2 + dy;
    let _ = syscall::win_fill(draw, x as u64, y as u64, EYE as u64, EYE as u64, 0x000000);
    let _ = syscall::win_redraw(layer);
}
