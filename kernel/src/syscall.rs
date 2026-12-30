//! システムコール。アプリは `syscall` で OS の機能を頼む。
//!
//! MSR の番号は Intel SDM の値。
//! IA32_EFER  0xC0000080
//! IA32_STAR  0xC0000081
//! IA32_LSTAR 0xC0000082
//! IA32_FMASK 0xC0000084

use crate::printk;
use crate::segment;
use core::arch::{asm, naked_asm};

const IA32_EFER: u32 = 0xc000_0080;
const IA32_STAR: u32 = 0xc000_0081;
const IA32_LSTAR: u32 = 0xc000_0082;
const IA32_FMASK: u32 = 0xc000_0084;

/// ログを出すシステムコール番号。
pub const SYS_LOG: u64 = 0x8000_0000;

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
        "push rdi",
        "push rsi",
        "push rdx",
        "push r8",
        "push r9",
        "push r10",
        "mov rcx, r10", // 第4引数は R10 に入っているので RCX へ戻す
        "and eax, 0x7fffffff",
        // 呼び出し規約に合わせて、番号と引数を RDI, RSI, RDX へ移す。
        "mov rdx, rsi",
        "mov rsi, rdi",
        "mov rdi, rax",
        "call {handler}",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdx",
        "pop rsi",
        "pop rdi",
        "pop r11",
        "pop rcx",
        "sysretq",
        handler = sym syscall_handler,
    );
}

extern "sysv64" fn syscall_handler(number: u64, arg1: u64, arg2: u64) -> u64 {
    // 入口で最上位ビットを落としているので、LogString は 0 になる。
    if number == 0 {
        return log_string(arg1, arg2);
    }
    u64::MAX
}

/// レベルと、長さ 1024 以下の文字列だけを受け付ける。
fn log_string(level: u64, text: u64) -> u64 {
    if level > 3 || text < 0xffff_8000_0000_0000 {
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
