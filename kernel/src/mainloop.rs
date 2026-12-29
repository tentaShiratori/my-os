//! 割り込みとメインループのあいだで、マウスとタイマの出来事を受け渡す。
//!
//! ハンドラは FIFO に積むだけにして、描画はメインループで行う。

use crate::interrupt;
use crate::queue::ArrayQueue;
use crate::xhci;
use core::ptr::addr_of_mut;

const QUEUE_SIZE: usize = 32;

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

static mut QUEUE: ArrayQueue<Message, QUEUE_SIZE> = ArrayQueue::new(Message::zero());

/// 割り込みハンドラから呼ばれる。マウスの移動とボタンを FIFO へ積む。
pub fn on_xhci_interrupt() {
    let Some(xhc) = xhci::controller() else {
        return;
    };

    while let Some(event) = xhc.take_event() {
        match event {
            xhci::HidEvent::Mouse { buttons, dx, dy } => unsafe {
                let _ = (*addr_of_mut!(QUEUE)).push(Message::Mouse { dx, dy, buttons });
            },
            xhci::HidEvent::Keyboard { prev, now } => {
                let mut keys = [0u8; 6];
                let count = crate::keyboard::newly_pressed(&prev, &now, &mut keys);
                let mut i = 0;
                while i < count {
                    let ascii = crate::keyboard::to_ascii(keys[i], now[0]);
                    if ascii != 0 {
                        unsafe {
                            let _ = (*addr_of_mut!(QUEUE)).push(Message::Key { ascii });
                        }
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
    unsafe {
        let _ = (*addr_of_mut!(QUEUE)).push(Message::Timer { value });
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

/// 空なら割り込みを待ってから、もう一度取り出す。
pub fn wait_for_message() -> Message {
    loop {
        interrupt::disable();
        let empty = unsafe { (*addr_of_mut!(QUEUE)).count_volatile() == 0 };
        if empty {
            // sti の直後に hlt すると、そのあいだの割り込みを取りこぼさない。
            interrupt::enable_and_halt();
            continue;
        }
        let message = unsafe { (*addr_of_mut!(QUEUE)).pop() };
        interrupt::enable();
        if let Some(message) = message {
            return message;
        }
    }
}
