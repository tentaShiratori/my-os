//! 左右キーでバーを動かし、スペースでボールを出す。
//!
//! 得点や残機はない。ボールが落ちたら、またスペースを待つ。

#![no_std]
#![no_main]

use syscall::AppEvent;

const WIDTH: i32 = 240;
const HEIGHT: i32 = 200;
const KEY_RIGHT: u64 = 0x4f;
const KEY_LEFT: u64 = 0x50;
const KEY_SPACE: u64 = 0x2c;

const COLS: i32 = 8;
const ROWS: i32 = 3;
const BRICK_W: i32 = 26;
const BRICK_H: i32 = 10;
const PADDLE_W: i32 = 40;
const PADDLE_H: i32 = 6;
const BALL: i32 = 4;

/// アプリの入口。
#[no_mangle]
pub extern "sysv64" fn _start(_argc: i32, _argv: *const *const u8) -> ! {
    let layer = match syscall::open_window(WIDTH as u64, HEIGHT as u64, 90, 60, "blocks") {
        Ok(id) => id,
        Err(_) => syscall::exit(1),
    };

    let mut bricks = [[true; COLS as usize]; ROWS as usize];
    let mut paddle_x = (WIDTH - PADDLE_W) / 2;
    let paddle_y = HEIGHT - 16;
    let mut ball_x = paddle_x + PADDLE_W / 2;
    let mut ball_y = paddle_y - BALL;
    let mut ball_vx = 2;
    let mut ball_vy = -2;
    let mut flying = false;
    let mut left = false;
    let mut right = false;

    draw_all(layer, &bricks, paddle_x, paddle_y, ball_x, ball_y);
    let _ = syscall::create_timer(syscall::TIMER_ONESHOT_REL, 1, 30);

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
        if event.kind == syscall::EVENT_KEY {
            let press = event.arg3 == 1;
            if event.arg1 == KEY_LEFT {
                left = press;
            }
            if event.arg1 == KEY_RIGHT {
                right = press;
            }
            if event.arg1 == KEY_SPACE && press && !flying {
                flying = true;
                ball_vx = 2;
                ball_vy = -2;
            }
        }
        if event.kind == syscall::EVENT_TIMER {
            if left {
                paddle_x -= 6;
            }
            if right {
                paddle_x += 6;
            }
            if paddle_x < 4 {
                paddle_x = 4;
            }
            if paddle_x + PADDLE_W > WIDTH - 4 {
                paddle_x = WIDTH - 4 - PADDLE_W;
            }
            if flying {
                ball_x += ball_vx;
                ball_y += ball_vy;
                if ball_x < 4 || ball_x + BALL > WIDTH - 4 {
                    ball_vx = -ball_vx;
                }
                if ball_y < 24 {
                    ball_vy = -ball_vy;
                }
                hit_bricks(&mut bricks, &mut ball_x, &mut ball_y, &mut ball_vx, &mut ball_vy);
                if ball_y + BALL >= paddle_y
                    && ball_y <= paddle_y + PADDLE_H
                    && ball_x + BALL >= paddle_x
                    && ball_x <= paddle_x + PADDLE_W
                    && ball_vy > 0
                {
                    ball_vy = -ball_vy;
                }
                if ball_y > HEIGHT {
                    flying = false;
                }
            }
            if !flying {
                ball_x = paddle_x + (PADDLE_W - BALL) / 2;
                ball_y = paddle_y - BALL;
            }
            draw_all(layer, &bricks, paddle_x, paddle_y, ball_x, ball_y);
            let _ = syscall::create_timer(syscall::TIMER_ONESHOT_REL, 1, 30);
        }
    }
    let _ = syscall::close_window(layer);
    syscall::exit(0);
}

fn hit_bricks(
    bricks: &mut [[bool; COLS as usize]; ROWS as usize],
    ball_x: &mut i32,
    ball_y: &mut i32,
    ball_vx: &mut i32,
    ball_vy: &mut i32,
) {
    let mut row = 0;
    while row < ROWS {
        let mut col = 0;
        while col < COLS {
            if bricks[row as usize][col as usize] {
                let x = 8 + col * (BRICK_W + 2);
                let y = 28 + row * (BRICK_H + 2);
                if *ball_x + BALL >= x
                    && *ball_x <= x + BRICK_W
                    && *ball_y + BALL >= y
                    && *ball_y <= y + BRICK_H
                {
                    bricks[row as usize][col as usize] = false;
                    *ball_vy = -*ball_vy;
                    let _ = ball_x;
                    let _ = ball_vx;
                    return;
                }
            }
            col += 1;
        }
        row += 1;
    }
}

fn draw_all(
    layer: u64,
    bricks: &[[bool; COLS as usize]; ROWS as usize],
    paddle_x: i32,
    paddle_y: i32,
    ball_x: i32,
    ball_y: i32,
) {
    let draw = layer | syscall::LAYER_NO_REDRAW;
    let _ = syscall::win_fill(
        draw,
        4,
        24,
        (WIDTH - 8) as u64,
        (HEIGHT - 28) as u64,
        0x000000,
    );
    let colors = [0xff4040u32, 0x40ff40, 0x4080ff];
    let mut row = 0;
    while row < ROWS {
        let mut col = 0;
        while col < COLS {
            if bricks[row as usize][col as usize] {
                let x = 8 + col * (BRICK_W + 2);
                let y = 28 + row * (BRICK_H + 2);
                let _ = syscall::win_fill(
                    draw,
                    x as u64,
                    y as u64,
                    BRICK_W as u64,
                    BRICK_H as u64,
                    colors[row as usize],
                );
            }
            col += 1;
        }
        row += 1;
    }
    let _ = syscall::win_fill(
        draw,
        paddle_x as u64,
        paddle_y as u64,
        PADDLE_W as u64,
        PADDLE_H as u64,
        0xffffff,
    );
    let _ = syscall::win_fill(draw, ball_x as u64, ball_y as u64, BALL as u64, BALL as u64, 0xfff100);
    let _ = syscall::win_redraw(layer);
}
