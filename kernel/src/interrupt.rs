//! 割り込みの受け付け。IDT を作り、xHCI 用の入口を登録する。
//!
//! C++ では `__attribute__((interrupt))` がレジスタ退避と `iret` を付けてくれる。
//! Rust の安定版には同じ属性が無いので、入口だけを短いアセンブリで書き、
//! 本体は普通の Rust 関数にする。

use core::arch::{asm, naked_asm};
use core::ptr::addr_of;

const IDT_LEN: usize = 256;
/// xHCI の割り込みに使うベクタ番号。
pub const XHCI_VECTOR: u8 = 0x40;
/// Local APIC タイマの割り込みに使うベクタ番号。
pub const TIMER_VECTOR: u8 = 0x41;

const APIC_EOI: u64 = 0xfee0_00b0;
const APIC_ID: u64 = 0xfee0_0020;
const APIC_SVR: u64 = 0xfee0_00f0;

/// IDT の1件。64ビットの割り込みゲートは 16 バイト。
#[repr(C)]
#[derive(Clone, Copy)]
struct IdtEntry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    type_attr: u8,
    offset_mid: u16,
    offset_high: u32,
    reserved: u32,
}

impl IdtEntry {
    const fn empty() -> Self {
        Self {
            offset_low: 0,
            selector: 0,
            ist: 0,
            type_attr: 0,
            offset_high: 0,
            offset_mid: 0,
            reserved: 0,
        }
    }

    fn set_handler(&mut self, handler: u64, selector: u16) {
        self.offset_low = handler as u16;
        self.selector = selector;
        self.ist = 0;
        // present=1, DPL=0, type=14（割り込みゲート）
        self.type_attr = 0x8e;
        self.offset_mid = (handler >> 16) as u16;
        self.offset_high = (handler >> 32) as u32;
        self.reserved = 0;
    }
}

/// lidt に渡す 10 バイトの入れ物。
#[repr(C, packed)]
struct Idtr {
    limit: u16,
    base: u64,
}

static mut IDT: [IdtEntry; IDT_LEN] = [IdtEntry::empty(); IDT_LEN];

/// 割り込みを止める。
pub fn disable() {
    unsafe {
        asm!("cli", options(nomem, nostack));
    }
}

/// 割り込みを許可する。
pub fn enable() {
    unsafe {
        asm!("sti", options(nomem, nostack));
    }
}

/// 割り込みが許可されているか。フラグレジスタの IF ビットを見る。
pub fn enabled() -> bool {
    let flags: u64;
    unsafe {
        asm!("pushfq", "pop {}", out(reg) flags, options(nomem, preserves_flags));
    }
    flags & 0x200 != 0
}

/// 割り込みを許可してから、次の割り込みまで CPU を休ませる。
/// `sti` の直後の `hlt` は、その間に割り込みを取りこぼさない組み合わせ。
pub fn enable_and_halt() {
    unsafe {
        asm!("sti", "hlt", options(nomem, nostack));
    }
}

/// Local APIC の ID。MSI の届け先に使う。
pub fn local_apic_id() -> u8 {
    let value = unsafe { read_mmio_u32(APIC_ID) };
    (value >> 24) as u8
}

/// 割り込み処理の終わりを Local APIC へ知らせる。
pub fn notify_end_of_interrupt() {
    unsafe {
        write_mmio_u32(APIC_EOI, 0);
    }
}

/// IDT を作り、xHCI 用の入口を登録して CPU に読み込ませる。
pub fn init(code_selector: u16) {
    disable();
    mask_pic();
    enable_local_apic();

    unsafe {
        let idt = &mut *core::ptr::addr_of_mut!(IDT);
        let mut i = 0;
        while i < IDT_LEN {
            idt[i].set_handler(default_handler as *const () as u64, code_selector);
            i += 1;
        }
        idt[XHCI_VECTOR as usize].set_handler(xhci_handler as *const () as u64, code_selector);
        idt[TIMER_VECTOR as usize].set_handler(timer_handler as *const () as u64, code_selector);

        let idtr = Idtr {
            limit: (core::mem::size_of::<[IdtEntry; IDT_LEN]>() - 1) as u16,
            base: addr_of!(IDT) as u64,
        };
        asm!("lidt [{}]", in(reg) &idtr, options(readonly, nostack, preserves_flags));
    }
}

/// 8259 PIC を全部マスクする。これ以降の外部割り込みは Local APIC 経由にする。
fn mask_pic() {
    unsafe {
        outb(0xa1, 0xff);
        outb(0x21, 0xff);
    }
}

/// Local APIC をソフトウェアから使える状態にする。
fn enable_local_apic() {
    unsafe {
        let svr = read_mmio_u32(APIC_SVR);
        // ビット8がソフトウェア許可。スプリアス割り込みのベクタは 0xff にしておく。
        write_mmio_u32(APIC_SVR, (svr | 0x100) & !0xff | 0xff);
    }
}

/// 登録していない割り込みが来たときの入口。何もせず戻る。
#[unsafe(naked)]
extern "C" fn default_handler() {
    naked_asm!("iretq");
}

/// xHCI 割り込みの入口。レジスタを退避してから Rust の処理を呼ぶ。
#[unsafe(naked)]
extern "C" fn xhci_handler() {
    naked_asm!(
        "push rax",
        "push rcx",
        "push rdx",
        "push rsi",
        "push rdi",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "call {handler}",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdi",
        "pop rsi",
        "pop rdx",
        "pop rcx",
        "pop rax",
        "iretq",
        handler = sym xhci_interrupt,
    );
}

/// 割り込みの本体。イベントを FIFO に積み、EOI を送る。
extern "C" fn xhci_interrupt() {
    crate::mainloop::on_xhci_interrupt();
    notify_end_of_interrupt();
}

/// APIC タイマ割り込みの入口。
#[unsafe(naked)]
extern "C" fn timer_handler() {
    naked_asm!(
        "push rax",
        "push rcx",
        "push rdx",
        "push rsi",
        "push rdi",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "call {handler}",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdi",
        "pop rsi",
        "pop rdx",
        "pop rcx",
        "pop rax",
        "iretq",
        handler = sym timer_interrupt,
    );
}

/// tick を進め、期限が来たタイマをキューへ入れる。最後に必ず EOI を送る。
/// 切り替え用の通知はメインの待ち行列へ入れず、EOI のあとでタスクを切り替える。
extern "C" fn timer_interrupt() {
    crate::timer::on_interrupt();
    notify_end_of_interrupt();
    // 論理タイマは 10 ミリ秒ごと。切り替えは 20 ミリ秒ごと。
    if crate::task::ready() && crate::timer::tick() % 2 == 0 {
        crate::task::switch_next();
    }
}

unsafe fn read_mmio_u32(addr: u64) -> u32 {
    core::ptr::read_volatile(addr as *const u32)
}

unsafe fn write_mmio_u32(addr: u64, value: u32) {
    core::ptr::write_volatile(addr as *mut u32, value);
}

unsafe fn outb(port: u16, value: u8) {
    asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags));
}
