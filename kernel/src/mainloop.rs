//! 割り込みから、メインのタスクへ出来事を送る。
//!
//! ハンドラは待ち行列に積むだけにして、描画はメインのタスクで行う。
//! 通知先はメイン（ID 1）。積んだあと、メインが眠っていれば起こす。
//! ほかのタスクは、窓の移動や描画をメインへ頼み、終わるまで待つ。

use crate::task;
use crate::xhci;

/// 窓への操作。座標は、移動なら画面、描画なら窓の左上から。
#[derive(Clone, Copy)]
pub enum WindowOp {
    Move { layer: usize, x: i32, y: i32 },
    MoveRel { layer: usize, dx: i32, dy: i32 },
    Draw { layer: usize },
    /// 窓を手前へ出し、選ばれた状態にする。
    Activate { layer: usize },
    /// 窓を閉じる。
    Close { layer: usize },
    DrawRect {
        layer: usize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
}

/// メインループが受け取る出来事。
#[derive(Clone, Copy)]
pub enum Message {
    Mouse { dx: i8, dy: i8, buttons: u8 },
    /// 論理タイマの期限が来た。`value` は登録したときに決めた番号。
    Timer { value: i64 },
    /// 新しく押されたキー。`ascii` は文字か後退キー。矢印は `keycode` だけが入る。
    Key {
        ascii: u8,
        keycode: u8,
        modifier: u8,
    },
    /// ほかのタスクからの、窓の操作依頼。
    WindowOp { from: u64, op: WindowOp },
    /// メインが依頼を終えた印。
    Done,
}

impl Message {
    pub const fn zero() -> Self {
        Self::Mouse {
            dx: 0,
            dy: 0,
            buttons: 0,
        }
    }
}

/// 割り込みハンドラから呼ばれる。マウスとキーボードの出来事をメインへ送る。
pub fn on_xhci_interrupt() {
    let Some(xhc) = xhci::controller() else {
        return;
    };

    while let Some(event) = xhc.take_event() {
        match event {
            xhci::HidEvent::Mouse { buttons, dx, dy } => {
                task::send_message(task::MAIN_TASK, Message::Mouse { dx, dy, buttons });
            }
            xhci::HidEvent::Keyboard { prev, now } => {
                let mut keys = [0u8; 6];
                let count = crate::keyboard::newly_pressed(&prev, &now, &mut keys);
                let mut i = 0;
                while i < count {
                    let ascii = crate::keyboard::to_ascii(keys[i], now[0]);
                    // 矢印は文字にならないので、キーコードも一緒に送る。
                    if ascii != 0 || keys[i] == 0x51 || keys[i] == 0x52 || keys[i] == 20 {
                        task::send_message(
                            task::MAIN_TASK,
                            Message::Key {
                                ascii,
                                keycode: keys[i],
                                modifier: now[0],
                            },
                        );
                    }
                    i += 1;
                }
            }
        }
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

/// 論理タイマの期限が来たときに、割り込みハンドラから呼ばれる。
pub fn on_timer(value: i64) {
    task::send_message(task::MAIN_TASK, Message::Timer { value });
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

/// 自分の待ち行列から取り出す。空なら眠る。
pub fn wait_for_message() -> Message {
    task::receive_message()
}

/// 返事を待つあいだに届いた点滅。ターミナルのタスクだけが使う。
static mut PENDING_BLINK: bool = false;
/// 返事を待つあいだに届いたキー。落とさないように覚えておく。
static mut PENDING_KEYS: [(u8, u8, u8); 16] = [(0, 0, 0); 16];
static mut PENDING_KEY_LEN: usize = 0;

pub fn take_pending_blink() -> bool {
    unsafe {
        let pending = PENDING_BLINK;
        PENDING_BLINK = false;
        pending
    }
}

pub fn take_pending_key() -> Option<(u8, u8, u8)> {
    unsafe {
        if PENDING_KEY_LEN == 0 {
            return None;
        }
        let key = PENDING_KEYS[0];
        let mut i = 1;
        while i < PENDING_KEY_LEN {
            PENDING_KEYS[i - 1] = PENDING_KEYS[i];
            i += 1;
        }
        PENDING_KEY_LEN -= 1;
        Some(key)
    }
}

fn push_pending_key(ascii: u8, keycode: u8, modifier: u8) {
    unsafe {
        if PENDING_KEY_LEN < 16 {
            PENDING_KEYS[PENDING_KEY_LEN] = (ascii, keycode, modifier);
            PENDING_KEY_LEN += 1;
        }
    }
}

/// メインへ窓の操作を頼み、終わるまで待つ。
pub fn request_window(op: WindowOp) {
    let from = task::current_id();
    task::send_message(task::MAIN_TASK, Message::WindowOp { from, op });
    loop {
        match task::receive_message() {
            Message::Done => return,
            Message::Timer { value } if value == crate::terminal::BLINK => unsafe {
                PENDING_BLINK = true;
            },
            Message::Key {
                ascii,
                keycode,
                modifier,
            } => push_pending_key(ascii, keycode, modifier),
            _ => {}
        }
    }
}

/// メインが依頼を実行する。呼ぶのはメインのタスクだけ。
pub fn run_window_op(op: WindowOp) {
    crate::layer::with_layers(|layers| match op {
        WindowOp::Move { layer, x, y } => layers.move_to(layer, x, y),
        WindowOp::MoveRel { layer, dx, dy } => layers.move_by(layer, dx, dy),
        WindowOp::Draw { layer } => layers.draw_id(layer),
        WindowOp::Activate { layer } => {
            layers.activate_clicked(layer, crate::layer::mouse_layer());
        }
        WindowOp::Close { layer } => {
            layers.remove(layer);
            // 閉じた窓のあと、ターミナルへキーが戻るようにする。
            layers.activate_clicked(crate::terminal::layer_id(), crate::layer::mouse_layer());
        }
        WindowOp::DrawRect {
            layer,
            x,
            y,
            w,
            h,
        } => layers.draw_id_rect(layer, x, y, w, h),
    });
}
