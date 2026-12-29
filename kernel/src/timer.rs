//! Local APIC タイマ。描画にかかった時間を数える。
//!
//! カウンタは大きい値から 0 へ減る。開始時と終了時の差が、かかった時間になる。

const APIC_LVT_TIMER: u64 = 0xfee0_0320;
const APIC_INITIAL_COUNT: u64 = 0xfee0_0380;
const APIC_CURRENT_COUNT: u64 = 0xfee0_0390;
const APIC_DIVIDE: u64 = 0xfee0_03e0;

const START_COUNT: u32 = 0xffff_ffff;

/// 分周を 1 にし、ワンショットで数え始める。割り込みは出さない。
pub fn init() {
    unsafe {
        // 0b1011 は分周 1。
        write_mmio(APIC_DIVIDE, 0b1011);
        // ビット16でマスクし、割り込みを出さない。
        write_mmio(APIC_LVT_TIMER, 1 << 16);
        write_mmio(APIC_INITIAL_COUNT, START_COUNT);
    }
}

/// 数え直す。
pub fn start() {
    unsafe {
        write_mmio(APIC_INITIAL_COUNT, START_COUNT);
    }
}

/// `start` してから減った値。
pub fn elapsed() -> u32 {
    let now = unsafe { read_mmio(APIC_CURRENT_COUNT) };
    START_COUNT.wrapping_sub(now)
}

unsafe fn read_mmio(addr: u64) -> u32 {
    core::ptr::read_volatile(addr as *const u32)
}

unsafe fn write_mmio(addr: u64, value: u32) {
    core::ptr::write_volatile(addr as *mut u32, value);
}
