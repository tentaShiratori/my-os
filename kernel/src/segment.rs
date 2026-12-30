//! GDT。64ビットでは区画分けには使わず、権限の区別に使う。
//!
//! 0: 使わない
//! 1: カーネルコード（セレクタ 8）
//! 2: カーネルデータ（セレクタ 16）
//! 3: アプリのデータ（セレクタ 27）。sysret の都合で、コードより前に置く
//! 4: アプリのコード（セレクタ 35）
//! 5-6: TSS。64ビットの TSS 記述子は 16 バイト

use core::arch::asm;
use core::ptr::addr_of;

pub const KERNEL_CS: u16 = 1 << 3;
pub const KERNEL_SS: u16 = 2 << 3;
/// アプリのデータ。リング3なので下位2ビットが 3。
pub const APP_SS: u16 = (3 << 3) | 3;
/// アプリのコード。リング3。
pub const APP_CS: u16 = (4 << 3) | 3;
pub const TSS_SEL: u16 = 5 << 3;

static mut GDT: [u64; 7] = [0; 7];

#[repr(C, packed)]
struct Gdtr {
    limit: u16,
    base: u64,
}

/// GDT を作り、CPU に読み込ませてからセグメントレジスタを載せ替える。
pub fn init() {
    unsafe {
        GDT[0] = 0;
        GDT[1] = code_descriptor(0);
        GDT[2] = data_descriptor(0);
        GDT[3] = data_descriptor(3);
        GDT[4] = code_descriptor(3);
        GDT[5] = 0;
        GDT[6] = 0;

        let gdtr = Gdtr {
            limit: (core::mem::size_of::<[u64; 7]>() - 1) as u16,
            base: addr_of!(GDT) as u64,
        };
        asm!("lgdt [{}]", in(reg) &gdtr, options(readonly, nostack, preserves_flags));
        load_data_segments(KERNEL_SS);
        load_code_segment(KERNEL_CS);
    }
}

/// TSS の場所を GDT に書き、タスクレジスタへ載せる。
pub fn set_tss(base: u64, limit: u16) {
    unsafe {
        // 64ビットのシステム記述子。前半と後半に分かれる。
        let limit = limit as u64;
        let low = (limit & 0xffff)
            | ((base & 0xffff) << 16)
            | (((base >> 16) & 0xff) << 32)
            | (0b1001 << 40) // type=9, 64ビット TSS
            | (1 << 47) // present
            | (((limit >> 16) & 0xf) << 48)
            | (((base >> 24) & 0xff) << 56);
        let high = base >> 32;
        GDT[5] = low;
        GDT[6] = high;
        asm!("ltr {0:x}", in(reg) TSS_SEL, options(nostack, preserves_flags));
    }
}

fn code_descriptor(dpl: u64) -> u64 {
    // P=1, S=1, type=実行/読み取り, L=1
    (1 << 47) | (dpl << 45) | (1 << 44) | (1 << 43) | (0b1010 << 40) | (1 << 53)
}

fn data_descriptor(dpl: u64) -> u64 {
    // P=1, S=1, type=読み書き
    (1 << 47) | (dpl << 45) | (1 << 44) | (1 << 41) | (1 << 54)
}

unsafe fn load_data_segments(selector: u16) {
    asm!(
        "mov ds, {0:x}",
        "mov es, {0:x}",
        "mov fs, {0:x}",
        "mov gs, {0:x}",
        "mov ss, {0:x}",
        in(reg) selector,
        options(nostack, preserves_flags),
    );
}

/// CS は mov では変えられないので、far return で載せ替える。
unsafe fn load_code_segment(selector: u16) {
    asm!(
        "lea rax, [rip + 2f]",
        "push {sel}",
        "push rax",
        "retfq",
        "2:",
        sel = in(reg) selector as u64,
        out("rax") _,
        options(preserves_flags),
    );
}
