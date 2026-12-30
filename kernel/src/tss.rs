//! TSS。リング3で割り込みが起きると、CPU はここの RSP0 をスタックに使う。
//!
//! RSP0 が 0 のままだと、割り込みの記録がアプリの引数ページを壊す。

use crate::memory;
use crate::segment;

#[repr(C, packed)]
struct Tss {
    reserved0: u32,
    rsp0: u64,
    rsp1: u64,
    rsp2: u64,
    reserved1: u64,
    ist: [u64; 7],
    reserved2: u64,
    reserved3: u16,
    iomap: u16,
}

static mut TSS: Tss = Tss {
    reserved0: 0,
    rsp0: 0,
    rsp1: 0,
    rsp2: 0,
    reserved1: 0,
    ist: [0; 7],
    reserved2: 0,
    reserved3: 0,
    iomap: 0,
};

/// 割り込み用スタック。8ページ = 32KiB。
const RSP0_PAGES: usize = 8;
static mut RSP0_STACK: u64 = 0;

/// メモリ管理のあとで呼ぶ。RSP0 用の場所を取り、TSS を CPU に教える。
pub fn init() {
    let stack = memory::allocate(RSP0_PAGES).expect("tss stack");
    unsafe {
        RSP0_STACK = stack;
        TSS.rsp0 = stack + (RSP0_PAGES as u64) * 4096;
        TSS.iomap = core::mem::size_of::<Tss>() as u16;
        segment::set_tss(
            core::ptr::addr_of!(TSS) as u64,
            (core::mem::size_of::<Tss>() - 1) as u16,
        );
    }
}

pub fn rsp0_top() -> u64 {
    unsafe { TSS.rsp0 }
}
