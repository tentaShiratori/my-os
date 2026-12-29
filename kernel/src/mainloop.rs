//! 割り込みから、メインのタスクへ出来事を送る。
//!
//! ハンドラは待ち行列に積むだけにして、描画はメインのタスクで行う。
//! 通知先はメイン（ID 1）。積んだあと、メインが眠っていれば起こす。

use crate::task;
use crate::xhci;

/// メインループが受け取る出来事。
#[derive(Clone, Copy)]
pub enum Message {
    Mouse { dx: i8, dy: i8, buttons: u8 },
    /// 論理タイマの期限が来た。`value` は登録したときに決めた番号。
    Timer { value: i64 },
    /// 新しく押されたキー。`ascii` は文字か、後退キーの 0x08。
    Key { ascii: u8 },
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
                    if ascii != 0 {
                        task::send_message(task::MAIN_TASK, Message::Key { ascii });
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
