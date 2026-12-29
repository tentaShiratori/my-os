//! システムコール。アプリは `syscall` で OS の機能を頼む。
//!
//! MSR の番号は Intel SDM の値。
//! IA32_EFER  0xC0000080
//! IA32_STAR  0xC0000081
//! IA32_LSTAR 0xC0000082
//! IA32_FMASK 0xC0000084
//!
//! アプリ側の番号（上位ビット付き）と、入口で下位だけにした番号:
//!
//! | アプリ | 下位 | 名前 | 引数 |
//! | 0x80000000 | 0x00 | LogString | レベル, 文字列 |
//! | 0x80000001 | 0x01 | PutString | fd, 文字列, 長さ。fd 1/2 は端末、それ以外はファイル |
//! | 0x80000002 | 0x02 | Exit | 終了コード |
//! | 0x80000003 | 0x03 | OpenWindow | 幅, 高さ, x, y, タイトル |
//! | 0x80000004 | 0x04 | WinWriteString | レイヤ, x, y, 色, 文字列 |
//! | 0x80000005 | 0x05 | WinFillRectangle | レイヤ, x, y, 幅, 高さ, 色 |
//! | 0x80000006 | 0x06 | GetCurrentTick | なし。値は tick、エラー側は 1秒あたりの tick 数 |
//! | 0x80000007 | 0x07 | WinRedraw | レイヤ |
//! | 0x80000008 | 0x08 | WinDrawLine | レイヤ, x0, y0, x1, y1, 色 |
//! | 0x80000009 | 0x09 | CloseWindow | レイヤ |
//! | 0x8000000a | 0x0a | ReadEvent | イベントの並び, 最大件数 |
//! | 0x8000000b | 0x0b | CreateTimer | モード, 通知値, ミリ秒 |
//! | 0x8000000c | 0x0c | OpenFile | パス, フラグ。`@stdin` は fd 0。`O_CREAT` は 0x200 |
//! | 0x8000000d | 0x0d | ReadFile | fd, バッファ, 長さ。fd 0 はキーを待ち、Ctrl-D で 0 |
//! | 0x8000000e | 0x0e | DemandPages | ページ数, フラグ。戻り値は伸ばす前の終端 |
//! | 0x8000000f | 0x0f | MapFile | fd, 大きさの書き先, フラグ。戻り値は開始アドレス |
//!
//! 戻り値は RAX に値、RDX にエラー番号。エラー 0 が成功。

use crate::printk;
use crate::segment;
use core::arch::{asm, naked_asm};

const IA32_EFER: u32 = 0xc000_0080;
const IA32_STAR: u32 = 0xc000_0081;
const IA32_LSTAR: u32 = 0xc000_0082;
const IA32_FMASK: u32 = 0xc000_0084;

const APP_BASE: u64 = 0xffff_8000_0000_0000;

/// ログ。
pub const SYS_LOG: u64 = 0x00;
/// 文字列表示。
pub const SYS_PUT_STRING: u64 = 0x01;
/// 終了。
pub const SYS_EXIT: u64 = 0x02;
/// 窓を開く。
pub const SYS_OPEN_WINDOW: u64 = 0x03;
/// 窓へ文字を書く。
pub const SYS_WIN_WRITE_STRING: u64 = 0x04;
/// 矩形を塗る。
pub const SYS_WIN_FILL: u64 = 0x05;
/// いまの tick。
pub const SYS_GET_TICK: u64 = 0x06;
/// 窓を描き直す。
pub const SYS_WIN_REDRAW: u64 = 0x07;
/// 線を引く。
pub const SYS_WIN_LINE: u64 = 0x08;
/// 窓を閉じる。
pub const SYS_CLOSE_WINDOW: u64 = 0x09;
/// キーなどの出来事を待つ。
pub const SYS_READ_EVENT: u64 = 0x0a;
/// アプリ用のタイマを作る。
pub const SYS_CREATE_TIMER: u64 = 0x0b;
/// ファイルを開く。
pub const SYS_OPEN_FILE: u64 = 0x0c;
/// ファイルを読む。
pub const SYS_READ_FILE: u64 = 0x0d;
/// デマンドページを要求する。
pub const SYS_DEMAND_PAGES: u64 = 0x0e;
/// ファイルを仮想アドレスへ貼る。
pub const SYS_MAP_FILE: u64 = 0x0f;

/// レイヤ番号の上位に立てると、その場では画面へ写さない。
const LAYER_NO_REDRAW: u64 = 1 << 32;
/// 終了の出来事。
const EVENT_QUIT: u64 = 1;
/// マウスが動いた。
const EVENT_MOUSE_MOVE: u64 = 2;
/// マウスのボタンが変わった。
const EVENT_MOUSE_BUTTON: u64 = 3;
/// キーが押された、または離された。
const EVENT_KEY: u64 = 4;
/// アプリが作ったタイマの期限が来た。
const EVENT_TIMER: u64 = 5;
const KEY_Q: u8 = 20;
/// モードのビット0が1なら、いまから数える。
const TIMER_RELATIVE: u64 = 1;

const ENOENT: u64 = 2;
const E2BIG: u64 = 7;
const EBADF: u64 = 9;
const EFAULT: u64 = 14;
const EINVAL: u64 = 22;
const EISDIR: u64 = 21;
const ENOSPC: u64 = 28;
/// 書き込みで開く。newlib の `O_WRONLY`。
const O_WRONLY: u64 = 1;
/// 読み書きで開く。newlib の `O_RDWR`。
const O_RDWR: u64 = 2;
/// 無ければ作る。newlib の `O_CREAT`。
const O_CREAT: u64 = 0x200;
/// D のキーコード。Ctrl と一緒なら入力の終わり。
const KEY_D: u8 = 7;

/// ハンドラが RDX へ載せるエラー番号。
static mut SYSCALL_ERROR: u64 = 0;

/// 窓のタイトルを、レイヤが持ち続けられるように写す。
static mut TITLES: [[u8; 32]; 16] = [[0; 32]; 16];
static mut TITLE_LEN: [usize; 16] = [0; 16];
static mut TITLE_NEXT: usize = 0;

/// syscall / sysret を使えるようにする。
pub fn init() {
    unsafe {
        let efer = rdmsr(IA32_EFER);
        // SCE を足す。LME と LMA は、すでに 64ビットモードなので立っている。
        wrmsr(IA32_EFER, efer | 1);
        // syscall の行き先 CS は 8。sysret 用の値は 16|3。
        let star = ((0x13u64) << 48) | ((segment::KERNEL_CS as u64) << 32);
        wrmsr(IA32_STAR, star);
        wrmsr(IA32_LSTAR, syscall_entry as *const () as u64);
        // syscall の直後は割り込みを止める。アプリのスタックの上で
        // 割り込みが走ると、保存したレジスタや戻り先が壊れることがある。
        wrmsr(IA32_FMASK, 0x200);
    }
}

/// syscall の入口。この時点では、まだアプリのスタックの上にいる。
#[unsafe(naked)]
extern "C" fn syscall_entry() {
    naked_asm!(
        "push rcx", // 戻り先の RIP
        "push r11", // 戻り先の RFLAGS
        // syscall のあとアプリが使い続けるレジスタ。呼び出しで壊れないよう残す。
        "push rbx",
        "push rdi",
        "push rsi",
        "push rdx",
        "push r8",
        "push r9",
        "push r10",
        "push rax", // 上位ビット付きの番号。終了かどうかの判定に使う。
        // 文字表示などは、このあとメインの返事を待つ。アプリのスタックは小さいので、
        // CallApp が保存した OS のスタックへ移る。
        "mov rbx, rsp",
        "call {os_stack}",
        "test rax, rax",
        "jz 3f",
        "mov rsp, rax",
        "3:",
        // OS のスタックへ移ったので、割り込みを戻す。
        "sti",
        "push rbx", // アプリ側の RSP
        "mov r10, [rbx]",
        "push r10", // 番号
        // 保存位置: +0 番号, +8 r10, +16 r9, +24 r8, +32 rdx, +40 rsi, +48 rdi
        // CallApp が保存した RSP は 8 ずれている。ここまで 3 回積むと 16 の倍数になり、
        // 第7引数が call 直前の先頭に来る。境界合わせをこの上に足すと、色を読み違える。
        "mov r9, [rbx+16]",
        "push r9", // 第7引数
        "mov r9, [rbx+24]", // 第5引数
        "mov r8, [rbx+8]",  // 第4引数
        "mov rcx, [rbx+32]", // 第3引数
        "mov rdx, [rbx+40]", // 第2引数
        "mov rsi, [rbx+48]", // 第1引数
        "mov rdi, [rbx]",
        "and edi, 0x7fffffff",
        "call {handler}",
        "add rsp, 8", // 第7引数
        "mov rdx, [{error}]",
        "pop r10", // 番号
        "pop rbx", // アプリ側の RSP
        "cmp r10d, 0x80000002",
        "je 2f",
        "mov rsp, rbx",
        "add rsp, 8",
        "pop r10",
        "pop r9",
        "pop r8",
        "add rsp, 8",
        "pop rsi",
        "pop rdi",
        "pop rbx",
        "pop r11",
        "pop rcx",
        "sysretq",
        "2:",
        // RAX は OS のスタック、RDX は終了コード。
        // CallApp が積んだ、呼び出し側のレジスタを戻す。
        "mov rsp, rax",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rbp",
        "pop rbx",
        "mov rax, rdx",
        // syscall 入口で止めた割り込みを戻してから、呼び出し元へ返る。
        "sti",
        "ret",
        handler = sym syscall_handler,
        error = sym SYSCALL_ERROR,
        os_stack = sym crate::task::os_stack_top,
    );
}

extern "sysv64" fn syscall_handler(
    number: u64,
    arg1: u64,
    arg2: u64,
    arg3: u64,
    arg4: u64,
    arg5: u64,
    arg6: u64,
) -> u64 {
    let (value, error) = match number {
        SYS_LOG => (log_string(arg1, arg2), 0),
        SYS_PUT_STRING => put_string(arg1, arg2, arg3),
        SYS_EXIT => exit_app(arg1),
        SYS_OPEN_WINDOW => open_window(arg1, arg2, arg3, arg4, arg5),
        SYS_WIN_WRITE_STRING => win_write_string(arg1, arg2, arg3, arg4, arg5),
        SYS_WIN_FILL => win_fill(arg1, arg2, arg3, arg4, arg5, arg6),
        // エラー側に、1秒あたりの tick 数を入れる。本と同じ使い方。
        SYS_GET_TICK => (crate::timer::tick(), 100),
        SYS_WIN_REDRAW => win_redraw(arg1),
        SYS_WIN_LINE => win_line(arg1, arg2, arg3, arg4, arg5, arg6),
        SYS_CLOSE_WINDOW => close_window(arg1),
        SYS_READ_EVENT => read_event(arg1, arg2),
        SYS_CREATE_TIMER => create_timer(arg1, arg2, arg3),
        SYS_OPEN_FILE => open_file(arg1, arg2),
        SYS_READ_FILE => read_file(arg1, arg2, arg3),
        SYS_DEMAND_PAGES => demand_pages(arg1),
        SYS_MAP_FILE => map_file(arg1, arg2),
        _ => (0, EINVAL),
    };
    unsafe {
        SYSCALL_ERROR = error;
    }
    value
}

/// レベルと、長さ 1024 以下の文字列だけを受け付ける。
fn log_string(level: u64, text: u64) -> u64 {
    if level > 3 || text < APP_BASE {
        return u64::MAX;
    }
    let mut len = 0usize;
    unsafe {
        let ptr = text as *const u8;
        while len <= 1024 {
            if *ptr.add(len) == 0 {
                break;
            }
            len += 1;
        }
        if len > 1024 {
            return u64::MAX;
        }
        let bytes = core::slice::from_raw_parts(ptr, len);
        if let Ok(s) = core::str::from_utf8(bytes) {
            printk!("{}\n", s);
        }
    }
    0
}

/// fd へ書く。1 と 2 は端末、開いたファイルなら FAT へ書く。
fn put_string(fd: u64, text: u64, len: u64) -> (u64, u64) {
    if len > 1024 {
        return (0, E2BIG);
    }
    if text < APP_BASE {
        return (0, EFAULT);
    }
    let bytes = unsafe { core::slice::from_raw_parts(text as *const u8, len as usize) };
    match crate::task::desc_of(fd) {
        Some(crate::task::FileDesc::Terminal) => {
            crate::terminal::write_app(bytes);
            (len, 0)
        }
        Some(crate::task::FileDesc::Pipe { id, write: true }) => {
            let wrote = crate::pipe::write(id, bytes);
            (wrote as u64, 0)
        }
        Some(crate::task::FileDesc::File {
            entry_offset,
            offset,
            writable,
        }) => {
            if !writable {
                return (0, EBADF);
            }
            let wrote = crate::fat::write_at(entry_offset, offset, bytes);
            crate::task::advance_fd(fd, wrote as u32);
            (wrote as u64, 0)
        }
        _ => (0, EBADF),
    }
}

/// OS のスタックと終了コードを返し、入口が CallApp の次へ戻る。
fn exit_app(code: u64) -> (u64, u64) {
    let slot = crate::task::os_stack_slot();
    if slot == 0 {
        return (0, EINVAL);
    }
    let stack = unsafe { *(slot as *const u64) };
    (stack, code)
}

/// 窓を作り、レイヤ番号を返す。
fn open_window(width: u64, height: u64, x: u64, y: u64, title: u64) -> (u64, u64) {
    if width == 0 || height == 0 || width > 800 || height > 600 {
        return (0, EINVAL);
    }
    let Some(title) = copy_title(title) else {
        return (0, EFAULT);
    };
    let format = crate::graphics::pixel_format();
    let mut window = crate::window::Window::new(width as u32, height as u32, format);
    crate::window::draw_window(&mut window, title, true);
    let mut id = 0usize;
    crate::interrupt::disable();
    crate::layer::with_layers(|layers| {
        id = layers.add_below_mouse(
            crate::layer::Layer::new(window, x as i32, y as i32).with_title(title),
        );
        layers.set_draggable(id, true);
    });
    crate::interrupt::enable();
    crate::terminal::bind_layer_task(id, crate::task::current_id());
    crate::mainloop::request_window(crate::mainloop::WindowOp::Activate { layer: id });
    (id as u64, 0)
}

/// 窓へ文字を書き、その窓を描き直す。
fn win_write_string(layer: u64, x: u64, y: u64, color: u64, text: u64) -> (u64, u64) {
    let Some(bytes) = user_cstr(text) else {
        return (0, EFAULT);
    };
    let Ok(s) = core::str::from_utf8(bytes) else {
        return (0, EINVAL);
    };
    let id = layer_index(layer);
    if !layer_alive(id) {
        return (0, EBADF);
    }
    crate::interrupt::disable();
    crate::layer::with_layers(|layers| {
        layers.layer_mut(id).window.write_string(
            x as u32,
            y as u32,
            s,
            crate::window::rgb(color as u32),
            None,
            &crate::font::FONT_UNSCII_16,
        );
    });
    crate::interrupt::enable();
    maybe_redraw(layer);
    (0, 0)
}

fn copy_title(ptr: u64) -> Option<&'static str> {
    let bytes = user_cstr(ptr)?;
    let mut len = bytes.len();
    if len > 31 {
        len = 31;
    }
    unsafe {
        let slot = TITLE_NEXT % 16;
        TITLE_NEXT += 1;
        let mut i = 0;
        while i < len {
            TITLES[slot][i] = bytes[i];
            i += 1;
        }
        TITLES[slot][len] = 0;
        TITLE_LEN[slot] = len;
        let text = core::str::from_utf8_unchecked(&TITLES[slot][..len]);
        Some(text)
    }
}

fn layer_index(layer: u64) -> usize {
    (layer & 0xffff_ffff) as usize
}

fn layer_alive(id: usize) -> bool {
    let mut alive = false;
    crate::layer::with_layers(|layers| {
        alive = id < layers.len() && !layers.layer(id).removed;
    });
    alive
}

fn maybe_redraw(layer: u64) {
    if layer & LAYER_NO_REDRAW == 0 {
        let id = layer_index(layer);
        crate::mainloop::request_window(crate::mainloop::WindowOp::Draw { layer: id });
    }
}

fn win_fill(layer: u64, x: u64, y: u64, w: u64, h: u64, color: u64) -> (u64, u64) {
    let id = layer_index(layer);
    if !layer_alive(id) {
        return (0, EBADF);
    }
    crate::interrupt::disable();
    crate::layer::with_layers(|layers| {
        layers.layer_mut(id).window.fill_rect(
            x as u32,
            y as u32,
            w as u32,
            h as u32,
            crate::window::rgb(color as u32),
        );
    });
    crate::interrupt::enable();
    maybe_redraw(layer);
    (0, 0)
}

fn win_redraw(layer: u64) -> (u64, u64) {
    let id = layer_index(layer);
    if !layer_alive(id) {
        return (0, EBADF);
    }
    crate::mainloop::request_window(crate::mainloop::WindowOp::Draw { layer: id });
    (0, 0)
}

fn win_line(layer: u64, x0: u64, y0: u64, x1: u64, y1: u64, color: u64) -> (u64, u64) {
    let id = layer_index(layer);
    if !layer_alive(id) {
        return (0, EBADF);
    }
    crate::interrupt::disable();
    crate::layer::with_layers(|layers| {
        draw_line(
            &mut layers.layer_mut(id).window,
            x0 as i32,
            y0 as i32,
            x1 as i32,
            y1 as i32,
            crate::window::rgb(color as u32),
        );
    });
    crate::interrupt::enable();
    maybe_redraw(layer);
    (0, 0)
}

/// 端の点も含めて、1画素ずつ線を引く。
fn draw_line(
    window: &mut crate::window::Window,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    color: common::PixelColor,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        if x0 >= 0 && y0 >= 0 {
            window.fill_rect(x0 as u32, y0 as u32, 1, 1, color);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

fn close_window(layer: u64) -> (u64, u64) {
    let id = layer_index(layer);
    if !layer_alive(id) {
        return (0, EBADF);
    }
    crate::terminal::bind_layer_task(id, 0);
    crate::mainloop::request_window(crate::mainloop::WindowOp::Close { layer: id });
    (0, 0)
}

/// アプリへ渡す出来事。並びはアプリ側の `AppEvent` と同じ。
#[repr(C)]
struct AppEvent {
    kind: u64,
    arg0: u64,
    arg1: u64,
    arg2: u64,
    arg3: u64,
    arg4: u64,
}

fn read_event(buf: u64, cap: u64) -> (u64, u64) {
    if buf < APP_BASE {
        return (0, EFAULT);
    }
    if cap == 0 {
        return (0, 0);
    }
    loop {
        if let Some((ascii, keycode, modifier, press)) = crate::mainloop::take_pending_key() {
            if let Some(event) = key_event(ascii, keycode, modifier, press) {
                write_event(buf, 0, event);
                return (1, 0);
            }
            continue;
        }
        let message = if let Some(pending) = crate::mainloop::take_pending_app() {
            pending
        } else {
            crate::task::receive_message()
        };
        match message {
            crate::mainloop::Message::Key {
                ascii,
                keycode,
                modifier,
                press,
            } => {
                if let Some(event) = key_event(ascii, keycode, modifier, press) {
                    write_event(buf, 0, event);
                    return (1, 0);
                }
            }
            crate::mainloop::Message::WindowClose { .. } => {
                write_event(
                    buf,
                    0,
                    AppEvent {
                        kind: EVENT_QUIT,
                        arg0: 0,
                        arg1: 0,
                        arg2: 0,
                        arg3: 0,
                        arg4: 0,
                    },
                );
                return (1, 0);
            }
            crate::mainloop::Message::MouseMove {
                x,
                y,
                dx,
                dy,
                buttons,
            } => {
                write_event(
                    buf,
                    0,
                    AppEvent {
                        kind: EVENT_MOUSE_MOVE,
                        arg0: x as u64,
                        arg1: y as u64,
                        arg2: dx as u64,
                        arg3: dy as u64,
                        arg4: buttons as u64,
                    },
                );
                return (1, 0);
            }
            crate::mainloop::Message::MouseButton {
                x,
                y,
                press,
                button,
            } => {
                write_event(
                    buf,
                    0,
                    AppEvent {
                        kind: EVENT_MOUSE_BUTTON,
                        arg0: x as u64,
                        arg1: y as u64,
                        arg2: press as u64,
                        arg3: button as u64,
                        arg4: 0,
                    },
                );
                return (1, 0);
            }
            crate::mainloop::Message::Timer { value } if value < 0 => {
                // アプリ用タイマは、登録のときに符号を反転してある。
                write_event(
                    buf,
                    0,
                    AppEvent {
                        kind: EVENT_TIMER,
                        arg0: (-value) as u64,
                        arg1: 0,
                        arg2: 0,
                        arg3: 0,
                        arg4: 0,
                    },
                );
                return (1, 0);
            }
            crate::mainloop::Message::Timer { value }
                if value == crate::terminal::BLINK =>
            {
                // アプリの待ちのあいだの点滅は、あとでターミナルが拾う。
            }
            _ => {}
        }
    }
}

fn key_event(ascii: u8, keycode: u8, modifier: u8, press: bool) -> Option<AppEvent> {
    if press && is_quit(keycode, modifier) {
        return Some(AppEvent {
            kind: EVENT_QUIT,
            arg0: 0,
            arg1: 0,
            arg2: 0,
            arg3: 0,
            arg4: 0,
        });
    }
    Some(AppEvent {
        kind: EVENT_KEY,
        arg0: modifier as u64,
        arg1: keycode as u64,
        arg2: ascii as u64,
        arg3: if press { 1 } else { 0 },
        arg4: 0,
    })
}

/// ファイルを開き、fd を返す。`@stdin` は標準入力の 0。
fn open_file(path: u64, flags: u64) -> (u64, u64) {
    let Some(bytes) = user_cstr(path) else {
        return (0, EFAULT);
    };
    let Ok(text) = core::str::from_utf8(bytes) else {
        return (0, EINVAL);
    };
    if text == "@stdin" {
        return (0, 0);
    }
    let access = flags & 3;
    let writable = access == O_WRONLY || access == O_RDWR;
    let located = crate::fat::locate(text);
    let loc = match located {
        Some((loc, post_slash, is_dir)) => {
            if post_slash || is_dir {
                return (0, EISDIR);
            }
            loc
        }
        None => {
            if flags & O_CREAT == 0 {
                return (0, ENOENT);
            }
            match crate::fat::create_file(text) {
                Ok(loc) => loc,
                Err(crate::fat::CreateError::IsDirectory) => return (0, EISDIR),
                Err(crate::fat::CreateError::NoSuchEntry) => return (0, ENOENT),
                Err(crate::fat::CreateError::NoSpace) => return (0, ENOSPC),
                Err(crate::fat::CreateError::BadName) => return (0, EINVAL),
            }
        }
    };
    // `"w"` は先頭から上書きする。追記はまだ無い。
    if writable {
        crate::fat::truncate(loc.entry_offset);
    }
    let fd = crate::task::alloc_fd(loc.entry_offset, writable);
    if fd == 0 {
        return (0, EINVAL);
    }
    (fd, 0)
}

/// fd から読む。戻り値は読めたバイト数。0 は終わり。
fn read_file(fd: u64, buf: u64, len: u64) -> (u64, u64) {
    if buf < APP_BASE {
        return (0, EFAULT);
    }
    if len == 0 {
        return (0, 0);
    }
    match crate::task::desc_of(fd) {
        Some(crate::task::FileDesc::Terminal) if fd == 0 => read_stdin(buf),
        Some(crate::task::FileDesc::Pipe { id, write: false }) => {
            let mut n = len as usize;
            if n > 4096 {
                n = 4096;
            }
            let mut tmp = [0u8; 4096];
            let got = crate::pipe::read(id, &mut tmp[..n]);
            unsafe {
                core::ptr::copy_nonoverlapping(tmp.as_ptr(), buf as *mut u8, got);
            }
            (got as u64, 0)
        }
        Some(crate::task::FileDesc::File {
            entry_offset,
            offset,
            ..
        }) => {
            let Some((cluster, size)) = crate::fat::file_meta(entry_offset) else {
                return (0, EBADF);
            };
            let mut n = len as usize;
            if n > 4096 {
                n = 4096;
            }
            let mut tmp = [0u8; 4096];
            let got = crate::fat::read_at(cluster, size, offset, &mut tmp[..n]);
            unsafe {
                core::ptr::copy_nonoverlapping(tmp.as_ptr(), buf as *mut u8, got);
            }
            crate::task::advance_fd(fd, got as u32);
            (got as u64, 0)
        }
        _ => (0, EBADF),
    }
}

/// キーを1つ待ち、押された文字を1バイト返す。Ctrl-D なら 0。
fn read_stdin(buf: u64) -> (u64, u64) {
    loop {
        if let Some((ascii, keycode, modifier, press)) = crate::mainloop::take_pending_key() {
            if let Some(result) = stdin_key(buf, ascii, keycode, modifier, press) {
                return result;
            }
            continue;
        }
        let message = if let Some(pending) = crate::mainloop::take_pending_app() {
            pending
        } else {
            crate::task::receive_message()
        };
        match message {
            crate::mainloop::Message::Key {
                ascii,
                keycode,
                modifier,
                press,
            } => {
                if let Some(result) = stdin_key(buf, ascii, keycode, modifier, press) {
                    return result;
                }
            }
            crate::mainloop::Message::Timer { value }
                if value == crate::terminal::BLINK =>
            {
                // 入力待ちの点滅は、あとでターミナルが拾う。
            }
            _ => {}
        }
    }
}

fn stdin_key(buf: u64, ascii: u8, keycode: u8, modifier: u8, press: bool) -> Option<(u64, u64)> {
    if !press {
        return None;
    }
    let ctrl = modifier & (crate::keyboard::MOD_LCTRL | crate::keyboard::MOD_RCTRL) != 0;
    if ctrl {
        let mut shown = [b'^', 0];
        shown[1] = upper_ascii(ascii);
        crate::terminal::write_app(&shown);
        if keycode == KEY_D {
            return Some((0, 0));
        }
        return None;
    }
    if ascii == 0 {
        return None;
    }
    unsafe {
        *(buf as *mut u8) = ascii;
    }
    crate::terminal::write_app(&[ascii]);
    Some((1, 0))
}

fn upper_ascii(c: u8) -> u8 {
    if c >= b'a' && c <= b'z' {
        c - 32
    } else {
        c
    }
}

/// デマンドページの範囲を伸ばし、伸ばす前の終端を返す。ページはまだ割り当てない。
fn demand_pages(num_pages: u64) -> (u64, u64) {
    if num_pages > 1024 {
        return (0, EINVAL);
    }
    (crate::task::extend_dpaging(num_pages), 0)
}

/// ファイルを、スタックの下の仮想アドレスへ貼る。ページテーブルはまだ触らない。
fn map_file(fd: u64, size_ptr: u64) -> (u64, u64) {
    let Some(crate::task::FileDesc::File { entry_offset, .. }) = crate::task::desc_of(fd) else {
        return (0, EBADF);
    };
    if size_ptr < APP_BASE {
        return (0, EFAULT);
    }
    let Some((_, size)) = crate::fat::file_meta(entry_offset) else {
        return (0, EBADF);
    };
    unsafe {
        *(size_ptr as *mut u64) = size as u64;
    }
    let begin = crate::task::push_file_map(fd, size as u64);
    if begin == 0 {
        return (0, EINVAL);
    }
    (begin, 0)
}

/// アプリ用タイマを作る。戻り値は、実際の期限をミリ秒に直した値。
fn create_timer(mode: u64, value: u64, timeout_ms: u64) -> (u64, u64) {
    if value == 0 || value > i64::MAX as u64 {
        return (0, EINVAL);
    }
    let freq = 100u64;
    let mut ticks = timeout_ms * freq / 1000;
    if ticks == 0 && timeout_ms > 0 {
        ticks = 1;
    }
    let now = crate::timer::tick();
    let deadline = if mode & TIMER_RELATIVE != 0 {
        now + ticks
    } else if ticks < now {
        now
    } else {
        ticks
    };
    // アプリへ渡すときは符号を戻す。メイン用の番号とぶつからないようにする。
    crate::timer::add_timer_for(deadline, -(value as i64), crate::task::current_id());
    (ticks * 1000 / freq, 0)
}

fn is_quit(keycode: u8, modifier: u8) -> bool {
    let ctrl = modifier & (crate::keyboard::MOD_LCTRL | crate::keyboard::MOD_RCTRL) != 0;
    keycode == KEY_Q && ctrl
}

fn write_event(buf: u64, index: u64, event: AppEvent) {
    unsafe {
        let slot = (buf as *mut AppEvent).add(index as usize);
        *slot = event;
    }
}

fn user_cstr(ptr: u64) -> Option<&'static [u8]> {
    if ptr < APP_BASE {
        return None;
    }
    let mut len = 0usize;
    unsafe {
        let p = ptr as *const u8;
        while len <= 1024 {
            if *p.add(len) == 0 {
                return Some(core::slice::from_raw_parts(p, len));
            }
            len += 1;
        }
    }
    None
}

unsafe fn rdmsr(msr: u32) -> u64 {
    let low: u32;
    let high: u32;
    asm!("rdmsr", in("ecx") msr, out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags));
    ((high as u64) << 32) | (low as u64)
}

unsafe fn wrmsr(msr: u32, value: u64) {
    let low = value as u32;
    let high = (value >> 32) as u32;
    asm!("wrmsr", in("ecx") msr, in("eax") low, in("edx") high, options(nomem, nostack, preserves_flags));
}
