//! 25行×80列のコンソール。文字を内部バッファに持ち、あふれたら1行スクロールして描き直す。

use crate::font::{BitmapFont, FONT_WIDTH, FONT_UNSCII_16};
use crate::graphics;
use common::PixelColor;
use core::fmt::{self, Write};
use core::ptr::addr_of_mut;

pub const COLUMNS: usize = 80;
pub const ROWS: usize = 25;

const FG: PixelColor = PixelColor::new(230, 230, 230);
const BG: PixelColor = PixelColor::new(0, 0, 0);

pub struct Console {
    font: &'static BitmapFont,
    buffer: [[u8; COLUMNS]; ROWS],
    cursor_col: usize,
    cursor_row: usize,
}

impl Console {
    pub fn new() -> Self {
        let mut console = Self {
            font: &FONT_UNSCII_16,
            buffer: [[b' '; COLUMNS]; ROWS],
            cursor_col: 0,
            cursor_row: 0,
        };
        console.clear();
        console
    }

    pub fn clear(&mut self) {
        self.buffer = [[b' '; COLUMNS]; ROWS];
        self.cursor_col = 0;
        self.cursor_row = 0;
        self.redraw();
    }

    pub fn put_char(&mut self, c: u8) {
        if c == b'\n' {
            self.newline();
            return;
        }
        if c == b'\r' {
            self.cursor_col = 0;
            return;
        }

        if self.cursor_col >= COLUMNS {
            self.newline();
        }

        self.buffer[self.cursor_row][self.cursor_col] = c;
        self.draw_cell(self.cursor_col, self.cursor_row);
        self.cursor_col += 1;
    }

    pub fn put_string(&mut self, text: &str) {
        for byte in text.bytes() {
            self.put_char(byte);
        }
    }

    fn newline(&mut self) {
        self.cursor_col = 0;
        if self.cursor_row + 1 < ROWS {
            self.cursor_row += 1;
            return;
        }
        self.scroll();
    }

    fn scroll(&mut self) {
        let mut row = 1;
        while row < ROWS {
            self.buffer[row - 1] = self.buffer[row];
            row += 1;
        }
        self.buffer[ROWS - 1] = [b' '; COLUMNS];
        self.cursor_row = ROWS - 1;
        self.redraw();
    }

    fn redraw(&self) {
        let mut row = 0;
        while row < ROWS {
            let mut col = 0;
            while col < COLUMNS {
                self.draw_cell(col, row);
                col += 1;
            }
            row += 1;
        }
    }

    fn draw_cell(&self, col: usize, row: usize) {
        let x = (col as u32) * FONT_WIDTH;
        let y = (row as u32) * self.font.height();
        let c = self.buffer[row][col];
        graphics::with_writer(|writer| {
            self.font.write_char(writer, x, y, c, FG, Some(BG));
        });
    }
}

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.put_string(s);
        Ok(())
    }
}

static mut CONSOLE: Option<Console> = None;

pub fn init() {
    unsafe {
        *addr_of_mut!(CONSOLE) = Some(Console::new());
    }
}

pub fn with_console<F: FnOnce(&mut Console)>(f: F) {
    unsafe {
        if let Some(console) = (*addr_of_mut!(CONSOLE)).as_mut() {
            f(console);
        }
    }
}

pub fn print_fmt(args: fmt::Arguments) {
    with_console(|console| {
        let _ = console.write_fmt(args);
    });
}

/// ログの重要度。コラムのログレベルに相当する。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Debug = 0,
    Info = 1,
    Warn = 2,
    Error = 3,
}

static mut CURRENT_LOG_LEVEL: LogLevel = LogLevel::Debug;

pub fn set_log_level(level: LogLevel) {
    unsafe {
        *addr_of_mut!(CURRENT_LOG_LEVEL) = level;
    }
}

pub fn log_fmt(level: LogLevel, args: fmt::Arguments) {
    let current = unsafe { *addr_of_mut!(CURRENT_LOG_LEVEL) };
    if (level as u8) < (current as u8) {
        return;
    }
    let tag = match level {
        LogLevel::Debug => "[DEBUG] ",
        LogLevel::Info => "[INFO] ",
        LogLevel::Warn => "[WARN] ",
        LogLevel::Error => "[ERROR] ",
    };
    print_fmt(format_args!("{}", tag));
    print_fmt(args);
}

/// C の `printk` に相当する。`{}` や `{:x}` で値を埋め込める。
#[macro_export]
macro_rules! printk {
    ($($arg:tt)*) => {
        $crate::console::print_fmt(format_args!($($arg)*))
    };
}

/// ログレベル付きの出力。設定より低いレベルは出さない。
#[macro_export]
macro_rules! log {
    ($level:expr, $($arg:tt)*) => {
        $crate::console::log_fmt($level, format_args!($($arg)*))
    };
}
