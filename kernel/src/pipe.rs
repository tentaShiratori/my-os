//! コマンドをつなぐパイプ。
//!
//! 中のバッファは 16 バイト。いっぱいなら書き手が待ち、空なら読み手が待つ。
//! 書き終わりのあと、読み手は 0 バイトを受け取って終わりを知る。

use crate::interrupt;
use crate::task;

const PIPE_MAX: usize = 4;
const BUF: usize = 16;

#[derive(Clone, Copy)]
struct Pipe {
    used: bool,
    buf: [u8; BUF],
    len: usize,
    write_done: bool,
    read_closed: bool,
    reader_waiting: u64,
    writer_waiting: u64,
}

impl Pipe {
    const fn empty() -> Self {
        Self {
            used: false,
            buf: [0; BUF],
            len: 0,
            write_done: false,
            read_closed: false,
            reader_waiting: 0,
            writer_waiting: 0,
        }
    }
}

static mut PIPES: [Pipe; PIPE_MAX] = [Pipe::empty(); PIPE_MAX];

/// 空いているパイプを1つ取る。無ければ `None`。
pub fn create() -> Option<usize> {
    let enabled = interrupt::enabled();
    interrupt::disable();
    let mut found = None;
    unsafe {
        let mut i = 0;
        while i < PIPE_MAX {
            if !PIPES[i].used {
                PIPES[i] = Pipe::empty();
                PIPES[i].used = true;
                found = Some(i);
                break;
            }
            i += 1;
        }
    }
    if enabled {
        interrupt::enable();
    }
    found
}

/// パイプへ書く。読み手が閉じるまで、全部書けるまで待つ。
pub fn write(id: usize, bytes: &[u8]) -> usize {
    let mut done = 0;
    while done < bytes.len() {
        let enabled = interrupt::enabled();
        interrupt::disable();
        let (closed, space) = unsafe {
            if id >= PIPE_MAX || !PIPES[id].used {
                (true, 0)
            } else if PIPES[id].read_closed {
                (true, 0)
            } else {
                (false, BUF - PIPES[id].len)
            }
        };
        if closed {
            if enabled {
                interrupt::enable();
            }
            return done;
        }
        if space == 0 {
            unsafe {
                PIPES[id].writer_waiting = task::current_id();
            }
            // 起こし損ねないよう、待ちの登録と睡眠のあいだは割り込みを止めたままにする。
            task::sleep_current_locked();
            if enabled {
                interrupt::enable();
            }
            continue;
        }
        let mut n = space;
        if n > bytes.len() - done {
            n = bytes.len() - done;
        }
        unsafe {
            let pipe = &mut PIPES[id];
            let mut i = 0;
            while i < n {
                pipe.buf[pipe.len] = bytes[done + i];
                pipe.len += 1;
                i += 1;
            }
            let reader = pipe.reader_waiting;
            pipe.reader_waiting = 0;
            if reader != 0 {
                task::wake(reader);
            }
        }
        if enabled {
            interrupt::enable();
        }
        done += n;
    }
    done
}

/// パイプから読む。データが無く、書き終わっていれば 0。
pub fn read(id: usize, out: &mut [u8]) -> usize {
    if out.is_empty() {
        return 0;
    }
    loop {
        let enabled = interrupt::enabled();
        interrupt::disable();
        let state = unsafe {
            if id >= PIPE_MAX || !PIPES[id].used {
                ReadState::Eof
            } else if PIPES[id].len > 0 {
                ReadState::Data
            } else if PIPES[id].write_done {
                ReadState::Eof
            } else {
                ReadState::Wait
            }
        };
        match state {
            ReadState::Eof => {
                if enabled {
                    interrupt::enable();
                }
                return 0;
            }
            ReadState::Wait => {
                unsafe {
                    PIPES[id].reader_waiting = task::current_id();
                }
                task::sleep_current_locked();
                if enabled {
                    interrupt::enable();
                }
            }
            ReadState::Data => {
                let mut n = unsafe { PIPES[id].len };
                if n > out.len() {
                    n = out.len();
                }
                unsafe {
                    let pipe = &mut PIPES[id];
                    let mut i = 0;
                    while i < n {
                        out[i] = pipe.buf[i];
                        i += 1;
                    }
                    let mut j = n;
                    while j < pipe.len {
                        pipe.buf[j - n] = pipe.buf[j];
                        j += 1;
                    }
                    pipe.len -= n;
                    let writer = pipe.writer_waiting;
                    pipe.writer_waiting = 0;
                    if writer != 0 {
                        task::wake(writer);
                    }
                }
                if enabled {
                    interrupt::enable();
                }
                return n;
            }
        }
    }
}

/// 書き終わり。読み手を起こす。
pub fn finish_write(id: usize) {
    let enabled = interrupt::enabled();
    interrupt::disable();
    unsafe {
        if id < PIPE_MAX && PIPES[id].used {
            PIPES[id].write_done = true;
            let reader = PIPES[id].reader_waiting;
            PIPES[id].reader_waiting = 0;
            if reader != 0 {
                task::wake(reader);
            }
        }
    }
    if enabled {
        interrupt::enable();
    }
}

/// 読み手がもう読まない。書き手を起こす。
pub fn close_read(id: usize) {
    let enabled = interrupt::enabled();
    interrupt::disable();
    unsafe {
        if id < PIPE_MAX && PIPES[id].used {
            PIPES[id].read_closed = true;
            let writer = PIPES[id].writer_waiting;
            PIPES[id].writer_waiting = 0;
            if writer != 0 {
                task::wake(writer);
            }
        }
    }
    if enabled {
        interrupt::enable();
    }
}

/// パイプを捨てる。
pub fn release(id: usize) {
    let enabled = interrupt::enabled();
    interrupt::disable();
    unsafe {
        if id < PIPE_MAX {
            PIPES[id] = Pipe::empty();
        }
    }
    if enabled {
        interrupt::enable();
    }
}

enum ReadState {
    Data,
    Wait,
    Eof,
}
