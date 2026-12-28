//! 25行×80列のコンソール。文字を内部バッファに持ち、あふれたら1行スクロールする。
//!
//! 第9章では、画面へ直接描かず、コンソール用ウィンドウの影バッファへ描く。
//! 速いスクロールでは、影バッファの画素を上へずらしてから、最終行だけ描き直す。

use crate::font::{BitmapFont, FONT_HEIGHT, FONT_UNSCII_16, FONT_WIDTH};
use crate::graphics;
use crate::layer;
use common::{PixelColor, PixelWriter};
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
    /// 影バッファをずらす速いスクロールを使うか。
    fast_scroll: bool,
}

impl Console {
    pub fn new() -> Self {
        let mut console = Self {
            font: &FONT_UNSCII_16,
            buffer: [[b' '; COLUMNS]; ROWS],
            cursor_col: 0,
            cursor_row: 0,
            fast_scroll: false,
        };
        console.clear();
        console
    }

    pub fn set_fast_scroll(&mut self, enabled: bool) {
        self.fast_scroll = enabled;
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

    /// 計測用に、1行スクロールする。
    pub fn scroll_for_measure(&mut self) {
        self.scroll();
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

        if self.fast_scroll && console_window_ready() {
            self.scroll_pixels();
            let mut col = 0;
            while col < COLUMNS {
                self.draw_cell(col, ROWS - 1);
                col += 1;
            }
        } else {
            self.redraw();
        }
    }

    fn scroll_pixels(&mut self) {
        layer::with_layers(|layers| {
            let id = console_window_id();
            layers.layer_mut(id).window.scroll_up(FONT_HEIGHT);
        });
        refresh_console();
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
        if console_window_ready() {
            layer::with_layers(|layers| {
                let id = console_window_id();
                let window = &mut layers.layer_mut(id).window;
                self.font.write_char(window, x, y, c, FG, Some(BG));
            });
            refresh_cell(x, y);
        } else {
            graphics::with_writer(|writer| {
                self.font.write_char(writer, x, y, c, FG, Some(BG));
            });
        }
    }
}

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.put_string(s);
        Ok(())
    }
}

static mut CONSOLE: Option<Console> = None;
static mut CONSOLE_WINDOW: Option<usize> = None;

pub fn init() {
    unsafe {
        *addr_of_mut!(CONSOLE) = Some(Console::new());
    }
}

/// コンソールの描画先を、レイヤ上のウィンドウにする。
pub fn attach_window(id: usize) {
    unsafe {
        *addr_of_mut!(CONSOLE_WINDOW) = Some(id);
    }
    with_console(|console| console.redraw());
}

pub fn set_fast_scroll(enabled: bool) {
    with_console(|console| console.set_fast_scroll(enabled));
}

pub fn scroll_for_measure() {
    with_console(|console| console.scroll_for_measure());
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

fn console_window_ready() -> bool {
    unsafe { (*addr_of_mut!(CONSOLE_WINDOW)).is_some() }
}

fn console_window_id() -> usize {
    unsafe { (*addr_of_mut!(CONSOLE_WINDOW)).unwrap_or(0) }
}

fn refresh_console() {
    let id = console_window_id();
    layer::with_layers(|layers| {
        let layer = layers.layer_mut(id);
        let x = layer.x;
        let y = layer.y;
        let w = layer.window.width() as i32;
        let h = layer.window.height() as i32;
        // layer の借用を終えてから描く。
        let _ = layer;
        layers.draw_rect(x, y, w, h);
    });
}

fn refresh_cell(x: u32, y: u32) {
    let id = console_window_id();
    layer::with_layers(|layers| {
        let layer = layers.layer_mut(id);
        let screen_x = layer.x + x as i32;
        let screen_y = layer.y + y as i32;
        let _ = layer;
        layers.draw_rect(screen_x, screen_y, FONT_WIDTH as i32, FONT_HEIGHT as i32);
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

// PixelWriter はフォント描画で使う。
#[allow(dead_code)]
fn _use_writer(writer: &mut dyn PixelWriter) {
    let _ = writer.width();
}
