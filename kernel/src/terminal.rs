//! 黒いターミナル窓。専用のタスクが、カーソルの点滅だけを行う。
//!
//! 文字の入力はまだしない。点滅のたびに、変わった矩形だけをメインへ頼む。

use crate::layer;
use crate::mainloop::{self, Message, WindowOp};
use crate::task;
use crate::window;

/// 点滅の通知。メインが 0.5 秒ごとにここへ転送する。
pub const BLINK: i64 = 2;

pub const COLS: u32 = 60;
pub const ROWS: u32 = 15;
/// 左右 4、上 24、下 4。中は 8×16 の文字が 60×15。
pub const WIDTH: u32 = 4 + COLS * 8 + 4;
pub const HEIGHT: u32 = 24 + ROWS * 16 + 4;

static mut LAYER_ID: usize = 0;
static mut TASK_ID: u64 = 0;

pub fn set_layer(id: usize) {
    unsafe {
        LAYER_ID = id;
    }
}

pub fn set_task(id: u64) {
    unsafe {
        TASK_ID = id;
    }
}

pub fn task_id() -> u64 {
    unsafe { TASK_ID }
}

fn layer_id() -> usize {
    unsafe { LAYER_ID }
}

/// 窓の中を黒く塗り、左上にカーソルを置く。割り込みを止めたまま呼ぶ。
pub fn draw_initial() {
    let id = layer_id();
    layer::with_layers(|layers| {
        let window = &mut layers.layer_mut(id).window;
        window.fill_rect(4, 24, COLS * 8, ROWS * 16, window::rgb(0x000000));
        // カーソルは 7×15。位置は内側の左上。
        window.fill_rect(4, 24, 7, 15, window::rgb(0xffffff));
    });
}

/// ターミナルのタスク。点滅の通知が来るまで眠る。
pub extern "C" fn task_entry() {
    let mut cursor_on = true;
    loop {
        let blink_now = if mainloop::take_pending_blink() {
            true
        } else {
            matches!(
                task::receive_message(),
                Message::Timer { value } if value == BLINK
            )
        };
        if blink_now {
            cursor_on = !cursor_on;
            blink(cursor_on);
        }
    }
}

fn blink(cursor_on: bool) {
    let id = layer_id();
    let color = if cursor_on {
        window::rgb(0xffffff)
    } else {
        window::rgb(0x000000)
    };
    // 影バッファを書くあいだだけ、切り替えを止める。
    crate::interrupt::disable();
    layer::with_layers(|layers| {
        layers
            .layer_mut(id)
            .window
            .fill_rect(4, 24, 7, 15, color);
    });
    crate::interrupt::enable();
    // 窓全体ではなく、カーソルの矩形だけ描き直してもらう。
    mainloop::request_window(WindowOp::DrawRect {
        layer: id,
        x: 4,
        y: 24,
        w: 7,
        h: 15,
    });
}
