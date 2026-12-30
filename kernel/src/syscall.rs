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
//! | 0x80000001 | 0x01 | PutString | fd, 文字列, 長さ |
//! | 0x80000002 | 0x02 | Exit | 終了コード |
//! | 0x80000003 | 0x03 | OpenWindow | 幅, 高さ, x, y, タイトル |
//! | 0x80000004 | 0x04 | WinWriteString | レイヤ, x, y, 色, 文字列 |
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

const E2BIG: u64 = 7;
const EBADF: u64 = 9;
const EFAULT: u64 = 14;
const EINVAL: u64 = 22;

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
        wrmsr(IA32_FMASK, 0);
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
        "push rbx", // アプリ側の RSP
        "mov r10, [rbx]",
        "push r10", // 番号
        // 保存位置: +0 番号, +8 r10, +16 r9, +24 r8, +32 rdx, +40 rsi, +48 rdi
        "mov r9, [rbx+16]",
        "push r9", // 第6引数
        "mov r9, [rbx+24]", // 第5引数
        "mov r8, [rbx+8]",  // 第4引数
        "mov rcx, [rbx+32]", // 第3引数
        "mov rdx, [rbx+40]", // 第2引数
        "mov rsi, [rbx+48]", // 第1引数
        "mov rdi, [rbx]",
        "and edi, 0x7fffffff",
        "sub rsp, 8",
        "call {handler}",
        "add rsp, 16",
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
        "mov rsp, rax",
        "mov rax, rdx",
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
    _arg6: u64,
) -> u64 {
    let (value, error) = match number {
        SYS_LOG => (log_string(arg1, arg2), 0),
        SYS_PUT_STRING => put_string(arg1, arg2, arg3),
        SYS_EXIT => exit_app(arg1),
        SYS_OPEN_WINDOW => open_window(arg1, arg2, arg3, arg4, arg5),
        SYS_WIN_WRITE_STRING => win_write_string(arg1, arg2, arg3, arg4, arg5),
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

/// fd が 1 なら、いまのターミナルへ書く。
fn put_string(fd: u64, text: u64, len: u64) -> (u64, u64) {
    if len > 1024 {
        return (0, E2BIG);
    }
    if fd != 1 {
        return (0, EBADF);
    }
    if text < APP_BASE {
        return (0, EFAULT);
    }
    let bytes = unsafe { core::slice::from_raw_parts(text as *const u8, len as usize) };
    crate::terminal::write_app(bytes);
    (len, 0)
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
        id = layers.add(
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
    let id = layer as usize;
    let mut ok = false;
    crate::interrupt::disable();
    crate::layer::with_layers(|layers| {
        if id < layers.len() {
            layers.layer_mut(id).window.write_string(
                x as u32,
                y as u32,
                s,
                crate::window::rgb(color as u32),
                None,
                &crate::font::FONT_UNSCII_16,
            );
            ok = true;
        }
    });
    crate::interrupt::enable();
    if !ok {
        return (0, EBADF);
    }
    crate::mainloop::request_window(crate::mainloop::WindowOp::Draw { layer: id });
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
