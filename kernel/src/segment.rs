//! カーネル用の GDT。64ビットモードでは区画分けには使わず、権限の区別に使う。
//!
//! 0: 使わない
//! 1: カーネルコード（セレクタ 8）
//! 2: カーネルデータとスタック（セレクタ 16）

use core::arch::asm;
use core::ptr::addr_of;

pub const KERNEL_CS: u16 = 1 << 3;
pub const KERNEL_SS: u16 = 2 << 3;

static mut GDT: [u64; 3] = [0; 3];

#[repr(C, packed)]
struct Gdtr {
    limit: u16,
    base: u64,
}

/// GDT を作り、CPU に読み込ませてからセグメントレジスタを載せ替える。
pub fn init() {
    unsafe {
        GDT[0] = 0;
        GDT[1] = code_descriptor();
        GDT[2] = data_descriptor();

        let gdtr = Gdtr {
            limit: (core::mem::size_of::<[u64; 3]>() - 1) as u16,
            base: addr_of!(GDT) as u64,
        };
        asm!("lgdt [{}]", in(reg) &gdtr, options(readonly, nostack, preserves_flags));
        load_data_segments(KERNEL_SS);
        load_code_segment(KERNEL_CS);
    }
}

fn code_descriptor() -> u64 {
    // P=1, DPL=0, S=1, type=実行/読み取り, L=1
    (1 << 47) | (1 << 44) | (1 << 43) | (0b1010 << 40) | (1 << 53)
}

fn data_descriptor() -> u64 {
    // P=1, DPL=0, S=1, type=読み書き
    (1 << 47) | (1 << 44) | (1 << 41) | (1 << 54)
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
