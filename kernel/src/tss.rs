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
const STACK_PAGES: usize = 8;
/// タイマ割り込みが使う IST の番号。IDT の IST 欄と同じ。
pub const IST_TIMER: u8 = 1;
static mut RSP0_STACK: u64 = 0;
static mut IST1_STACK: u64 = 0;

/// メモリ管理のあとで呼ぶ。RSP0 と IST1 用の場所を取り、TSS を CPU に教える。
pub fn init() {
    let stack = memory::allocate(STACK_PAGES).expect("tss stack");
    let ist = memory::allocate(STACK_PAGES).expect("ist stack");
    unsafe {
        RSP0_STACK = stack;
        IST1_STACK = ist;
        TSS.rsp0 = stack + (STACK_PAGES as u64) * 4096;
        // IST の番号は 1 から。配列の先頭が IST1。
        TSS.ist[0] = ist + (STACK_PAGES as u64) * 4096;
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
