//! 割り込みとメインループのあいだで、マウスの出来事を受け渡す。
//!
//! ハンドラは FIFO に積むだけにして、カーソルの描画はメインループで行う。

use crate::interrupt;
use crate::queue::ArrayQueue;
use crate::xhci;
use core::ptr::addr_of_mut;

const QUEUE_SIZE: usize = 32;

/// メインループが受け取る出来事。
#[derive(Clone, Copy)]
pub struct Message {
    pub dx: i8,
    pub dy: i8,
    /// ボタンの状態。左ボタンはビット0。
    pub buttons: u8,
}

impl Message {
    pub const fn zero() -> Self {
        Self {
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

    while let Some((buttons, dx, dy)) = xhc.take_mouse_report() {
        unsafe {
            let _ = (*addr_of_mut!(QUEUE)).push(Message { dx, dy, buttons });
        }
    }
    // メインループが古い個数を見続けないようにする。
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

/// メッセージがあれば取り出す。無ければ `None`。
pub fn receive_message() -> Option<Message> {
    interrupt::disable();
    let message = unsafe { (*addr_of_mut!(QUEUE)).pop() };
    interrupt::enable();
    message
}

/// 空なら割り込みを待ってから、もう一度取り出す準備をする。
pub fn wait_for_message() -> Message {
    loop {
        interrupt::disable();
        // 割り込み側が積んだ件数を、毎回メモリから読む。
        let empty = unsafe { (*addr_of_mut!(QUEUE)).count_volatile() == 0 };
        if empty {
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
