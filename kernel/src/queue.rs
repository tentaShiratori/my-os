//! 固定長のリングバッファ。先に入れたものを先に取り出す（FIFO）。
//!
//! ヒープがまだ無いので、配列の大きさをコンパイル時に決める。

/// 容量 `N` の待ち行列。満杯のときは新しい値を捨てる。
pub struct ArrayQueue<T: Copy, const N: usize> {
    data: [T; N],
    read: usize,
    write: usize,
    count: usize,
}

impl<T: Copy, const N: usize> ArrayQueue<T, N> {
    pub const fn new(zero: T) -> Self {
        Self {
            data: [zero; N],
            read: 0,
            write: 0,
            count: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// 割り込みハンドラが書き換える個数を、最適化で消されないように読む。
    pub fn count_volatile(&self) -> usize {
        unsafe { core::ptr::read_volatile(&self.count) }
    }

    pub fn is_full(&self) -> bool {
        self.count == N
    }

    /// 末尾へ入れる。満杯なら `false`。
    pub fn push(&mut self, value: T) -> bool {
        if self.is_full() {
            return false;
        }
        self.data[self.write] = value;
        self.write += 1;
        if self.write == N {
            self.write = 0;
        }
        self.count += 1;
        true
    }

    /// 先頭を取り出す。空なら `None`。
    pub fn pop(&mut self) -> Option<T> {
        if self.is_empty() {
            return None;
        }
        let value = self.data[self.read];
        self.read += 1;
        if self.read == N {
            self.read = 0;
        }
        self.count -= 1;
        Some(value)
    }
}
