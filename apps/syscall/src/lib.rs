//! アプリ共通のシステムコール。
//!
//! 本の `syscall.asm` と `newlib_support.c` に相当する。
//! 番号の上位ビットは、アプリからの呼び出しであることを示す。
//! 戻り値は `(値, エラー)` の組。エラーが 0 なら成功。

#![no_std]

use core::arch::asm;
use core::fmt::{self, Write};
use core::panic::PanicInfo;

/// ログを出す。
pub const SYS_LOG: u64 = 0x8000_0000;
/// ターミナルへ文字列を書く。
pub const SYS_PUT_STRING: u64 = 0x8000_0001;
/// アプリを終える。
pub const SYS_EXIT: u64 = 0x8000_0002;
/// 窓を開く。
pub const SYS_OPEN_WINDOW: u64 = 0x8000_0003;
/// 窓へ文字を書く。
pub const SYS_WIN_WRITE_STRING: u64 = 0x8000_0004;
/// 矩形を塗る。
pub const SYS_WIN_FILL: u64 = 0x8000_0005;
/// いまの tick。
pub const SYS_GET_TICK: u64 = 0x8000_0006;
/// 窓を描き直す。
pub const SYS_WIN_REDRAW: u64 = 0x8000_0007;
/// 線を引く。
pub const SYS_WIN_LINE: u64 = 0x8000_0008;
/// 窓を閉じる。
pub const SYS_CLOSE_WINDOW: u64 = 0x8000_0009;
/// 出来事を待つ。
pub const SYS_READ_EVENT: u64 = 0x8000_000a;
/// アプリ用のタイマを作る。
pub const SYS_CREATE_TIMER: u64 = 0x8000_000b;
/// ファイルを開く。
pub const SYS_OPEN_FILE: u64 = 0x8000_000c;
/// ファイルを読む。
pub const SYS_READ_FILE: u64 = 0x8000_000d;
/// デマンドページを要求する。
pub const SYS_DEMAND_PAGES: u64 = 0x8000_000e;
/// ファイルを仮想アドレスへ貼る。
pub const SYS_MAP_FILE: u64 = 0x8000_000f;

/// この旗をレイヤ番号に足すと、描いたあとすぐには画面へ写さない。
pub const LAYER_NO_REDRAW: u64 = 1 << 32;
/// 終了の出来事。
pub const EVENT_QUIT: u64 = 1;
/// マウスが動いた。
pub const EVENT_MOUSE_MOVE: u64 = 2;
/// マウスのボタンが変わった。
pub const EVENT_MOUSE_BUTTON: u64 = 3;
/// キーが押された、または離された。
pub const EVENT_KEY: u64 = 4;
/// タイマの期限が来た。
pub const EVENT_TIMER: u64 = 5;
/// いまから数えるタイマ。
pub const TIMER_ONESHOT_REL: u64 = 1;
/// 起動からの tick で数えるタイマ。
pub const TIMER_ONESHOT_ABS: u64 = 0;

/// アプリが受け取る出来事。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AppEvent {
    pub kind: u64,
    pub arg0: u64,
    pub arg1: u64,
    pub arg2: u64,
    pub arg3: u64,
    pub arg4: u64,
}

impl AppEvent {
    /// 空の出来事。
    pub const fn empty() -> Self {
        Self {
            kind: 0,
            arg0: 0,
            arg1: 0,
            arg2: 0,
            arg3: 0,
            arg4: 0,
        }
    }
}

/// 標準入力のファイル番号。
pub const FD_STDIN: u64 = 0;
/// 標準出力のファイル番号。
pub const FD_STDOUT: u64 = 1;
/// 標準エラーのファイル番号。
pub const FD_STDERR: u64 = 2;
/// 読み取り専用。
pub const O_RDONLY: u64 = 0;
/// 書き込み専用。
pub const O_WRONLY: u64 = 1;
/// 読み書き。
pub const O_RDWR: u64 = 2;
/// ファイルが無ければ作る。newlib と同じ 0x200。
pub const O_CREAT: u64 = 0x200;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    exit(1);
}

/// システムコールを1回呼ぶ。第4引数は `r10` に入れる。
pub fn syscall(
    number: u64,
    arg1: u64,
    arg2: u64,
    arg3: u64,
    arg4: u64,
    arg5: u64,
    arg6: u64,
) -> (u64, u64) {
    let value: u64;
    let error: u64;
    unsafe {
        asm!(
            "syscall",
            inout("rax") number => value,
            in("rdi") arg1,
            in("rsi") arg2,
            // rdx は第3引数であり、戻りではエラー番号になる。
            inout("rdx") arg3 => error,
            in("r10") arg4,
            in("r8") arg5,
            in("r9") arg6,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    (value, error)
}

/// アプリを終え、終了コードを OS へ渡す。
pub fn exit(code: i32) -> ! {
    syscall(SYS_EXIT, code as u64, 0, 0, 0, 0, 0);
    loop {}
}

/// 末尾 0 の文字列をログへ出す。
pub fn log_cstr(level: u64, text: *const u8) {
    syscall(SYS_LOG, level, text as u64, 0, 0, 0, 0);
}

/// ファイル番号へバイト列を書く。1 と 2 は端末、開いたファイルならそのファイル。
pub fn put_bytes(fd: u64, bytes: &[u8]) -> Result<u64, u64> {
    let (value, error) = syscall(
        SYS_PUT_STRING,
        fd,
        bytes.as_ptr() as u64,
        bytes.len() as u64,
        0,
        0,
        0,
    );
    if error == 0 {
        Ok(value)
    } else {
        Err(error)
    }
}

/// ターミナルへ文字列を書く。
pub fn print(text: &str) {
    let _ = put_bytes(FD_STDOUT, text.as_bytes());
}

/// 書式付きでターミナルへ書く。`core::fmt` を使う。
pub fn printf(args: fmt::Arguments) {
    let mut writer = TermWriter;
    let _ = writer.write_fmt(args);
}

struct TermWriter;

impl Write for TermWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        print(s);
        Ok(())
    }
}

/// `printf` と同じ使い方のマクロ。
#[macro_export]
macro_rules! printf {
    ($($arg:tt)*) => {
        $crate::printf(format_args!($($arg)*))
    };
}

/// 窓を開き、レイヤ番号を返す。
pub fn open_window(width: u64, height: u64, x: u64, y: u64, title: &str) -> Result<u64, u64> {
    // タイトルは、呼び出しのあいだこの場所に残す。
    static mut TITLE: [u8; 32] = [0; 32];
    let bytes = title.as_bytes();
    let mut len = bytes.len();
    if len > 31 {
        len = 31;
    }
    unsafe {
        let buf = &mut *core::ptr::addr_of_mut!(TITLE);
        let mut i = 0;
        while i < len {
            buf[i] = bytes[i];
            i += 1;
        }
        buf[len] = 0;
        let (value, error) = syscall(
            SYS_OPEN_WINDOW,
            width,
            height,
            x,
            y,
            buf.as_ptr() as u64,
            0,
        );
        if error == 0 {
            Ok(value)
        } else {
            Err(error)
        }
    }
}

/// 窓の指定位置へ、色付きの文字を書く。色は `0xRRGGBB`。
pub fn win_write_string(layer: u64, x: u64, y: u64, color: u32, text: &str) -> Result<(), u64> {
    static mut TEXT: [u8; 128] = [0; 128];
    let bytes = text.as_bytes();
    let mut len = bytes.len();
    if len > 127 {
        len = 127;
    }
    unsafe {
        let buf = &mut *core::ptr::addr_of_mut!(TEXT);
        let mut i = 0;
        while i < len {
            buf[i] = bytes[i];
            i += 1;
        }
        buf[len] = 0;
        let (_value, error) = syscall(
            SYS_WIN_WRITE_STRING,
            layer,
            x,
            y,
            color as u64,
            buf.as_ptr() as u64,
            0,
        );
        if error == 0 {
            Ok(())
        } else {
            Err(error)
        }
    }
}

fn check(value_error: (u64, u64)) -> Result<u64, u64> {
    if value_error.1 == 0 {
        Ok(value_error.0)
    } else {
        Err(value_error.1)
    }
}

/// 窓の矩形を塗る。色は `0xRRGGBB`。
pub fn win_fill(layer: u64, x: u64, y: u64, w: u64, h: u64, color: u32) -> Result<(), u64> {
    check(syscall(SYS_WIN_FILL, layer, x, y, w, h, color as u64)).map(|_| ())
}

/// いまの tick と、1秒あたりの tick 数。
pub fn get_tick() -> (u64, u64) {
    let (tick, freq) = syscall(SYS_GET_TICK, 0, 0, 0, 0, 0, 0);
    (tick, freq)
}

/// 窓を画面へ写す。
pub fn win_redraw(layer: u64) -> Result<(), u64> {
    check(syscall(SYS_WIN_REDRAW, layer, 0, 0, 0, 0, 0)).map(|_| ())
}

/// 窓に線を引く。
pub fn win_draw_line(layer: u64, x0: u64, y0: u64, x1: u64, y1: u64, color: u32) -> Result<(), u64> {
    check(syscall(
        SYS_WIN_LINE,
        layer,
        x0,
        y0,
        x1,
        y1,
        color as u64,
    ))
    .map(|_| ())
}

/// 窓を閉じる。
pub fn close_window(layer: u64) -> Result<(), u64> {
    check(syscall(SYS_CLOSE_WINDOW, layer, 0, 0, 0, 0, 0)).map(|_| ())
}

/// アプリ用タイマを作る。`value` が 0 なら失敗。戻り値は実際のミリ秒。
pub fn create_timer(mode: u64, value: u64, timeout_ms: u64) -> Result<u64, u64> {
    check(syscall(SYS_CREATE_TIMER, mode, value, timeout_ms, 0, 0, 0))
}

/// 出来事を待つ。書けた件数を返す。
pub fn read_event(events: &mut [AppEvent]) -> Result<u64, u64> {
    check(syscall(
        SYS_READ_EVENT,
        events.as_mut_ptr() as u64,
        events.len() as u64,
        0,
        0,
        0,
        0,
    ))
}

/// ファイルを開く。パスは末尾 0 の文字列。成功すると fd を返す。
pub fn open(path: *const u8, flags: u64) -> Result<u64, u64> {
    check(syscall(SYS_OPEN_FILE, path as u64, flags, 0, 0, 0, 0))
}

/// 文字列のパスでファイルを開く。
pub fn open_path(path: &str, flags: u64) -> Result<u64, u64> {
    static mut PATH: [u8; 64] = [0; 64];
    let bytes = path.as_bytes();
    let mut len = bytes.len();
    if len > 63 {
        len = 63;
    }
    unsafe {
        let buf = &mut *core::ptr::addr_of_mut!(PATH);
        let mut i = 0;
        while i < len {
            buf[i] = bytes[i];
            i += 1;
        }
        buf[len] = 0;
        open(buf.as_ptr(), flags)
    }
}

/// fd から読む。戻り値は読めたバイト数。0 なら終わり。
pub fn read(fd: u64, buf: &mut [u8]) -> Result<u64, u64> {
    check(syscall(
        SYS_READ_FILE,
        fd,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
        0,
        0,
        0,
    ))
}

/// デマンドページを要求する。戻り値は、伸ばす前の終端。
pub fn demand_pages(num_pages: u64) -> Result<u64, u64> {
    check(syscall(SYS_DEMAND_PAGES, num_pages, 0, 0, 0, 0, 0))
}

/// ファイルを仮想アドレスへ貼る。大きさは `file_size` へ書く。戻り値は開始アドレス。
pub fn map_file(fd: u64, file_size: &mut u64) -> Result<u64, u64> {
    check(syscall(
        SYS_MAP_FILE,
        fd,
        file_size as *mut u64 as u64,
        0,
        0,
        0,
        0,
    ))
}

/// ヒープを伸ばす。足りなければデマンドページを足す。失敗したら null。
pub fn sbrk(size: usize) -> *mut u8 {
    static mut DPAGE_END: u64 = 0;
    static mut PROGRAM_BREAK: u64 = 0;
    unsafe {
        if DPAGE_END == 0 || DPAGE_END < PROGRAM_BREAK + size as u64 {
            let pages = ((size + 4095) / 4096) as u64;
            let Ok(end) = demand_pages(pages) else {
                return core::ptr::null_mut();
            };
            PROGRAM_BREAK = end;
            DPAGE_END = end + 4096 * pages;
        }
        let prev = PROGRAM_BREAK;
        PROGRAM_BREAK += size as u64;
        prev as *mut u8
    }
}

/// 引数の文字列を読む。長すぎるときは途中で切る。
pub unsafe fn arg_bytes(ptr: *const u8) -> &'static [u8] {
    if ptr.is_null() {
        return &[];
    }
    let mut len = 0usize;
    while len < 64 && *ptr.add(len) != 0 {
        len += 1;
    }
    core::slice::from_raw_parts(ptr, len)
}

/// 10進の整数を読む。失敗したら `None`。
pub fn parse_i64(text: &[u8]) -> Option<i64> {
    if text.is_empty() {
        return None;
    }
    let mut i = 0usize;
    let mut sign = 1i64;
    if text[0] == b'-' {
        sign = -1;
        i = 1;
        if text.len() == 1 {
            return None;
        }
    }
    let mut value = 0i64;
    while i < text.len() {
        let c = text[i];
        if c < b'0' || c > b'9' {
            return None;
        }
        value = value.saturating_mul(10).saturating_add((c - b'0') as i64);
        i += 1;
    }
    Some(sign * value)
}
