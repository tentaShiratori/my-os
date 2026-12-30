//! Local APIC タイマと、期限つきの論理タイマ。
//!
//! 第12章では、PM タイマで 100 ミリ秒測り、APIC タイマの周波数を求める。
//! そのあと、論理タイマが 1 秒に 100 回進むように初期カウントを決める。

use crate::acpi;
use crate::interrupt;
use crate::mainloop;
use core::ptr::addr_of_mut;
use core::sync::atomic::{compiler_fence, Ordering};

const APIC_LVT_TIMER: u64 = 0xfee0_0320;
const APIC_INITIAL_COUNT: u64 = 0xfee0_0380;
const APIC_CURRENT_COUNT: u64 = 0xfee0_0390;
const APIC_DIVIDE: u64 = 0xfee0_03e0;

const DIVIDE_1: u32 = 0b1011;
const MAX_COUNT: u32 = 0xffff_ffff;
const MAX_TIMERS: usize = 32;

#[derive(Clone, Copy)]
struct Timer {
    timeout: u64,
    value: i64,
    /// 期限が来たときに知らせるタスク。0 ならメイン。
    task: u64,
}

static mut TICK: u64 = 0;
static mut FREQUENCY: u32 = 0;
static mut TIMERS: [Timer; MAX_TIMERS] = [Timer {
    timeout: 0,
    value: 0,
    task: 0,
}; MAX_TIMERS];
static mut TIMER_COUNT: usize = 0;

pub fn frequency() -> u32 {
    unsafe { FREQUENCY }
}

/// 周波数を測り、1 秒に 100 回の周期タイマを始める。
pub fn init() {
    unsafe {
        write_mmio(APIC_DIVIDE, DIVIDE_1);
        // 測るあいだは割り込みを出さない。ビット16でマスクする。
        write_mmio(APIC_LVT_TIMER, 1 << 16);
        write_mmio(APIC_INITIAL_COUNT, MAX_COUNT);
    }

    acpi::wait_millis(100);
    let elapsed = unsafe { MAX_COUNT - read_mmio(APIC_CURRENT_COUNT) };
    let freq = elapsed.saturating_mul(10);
    unsafe {
        FREQUENCY = freq;
    }

    let initial = if freq >= 100 { freq / 100 } else { 0x100_0000 };
    unsafe {
        write_mmio(APIC_LVT_TIMER, (1 << 17) | interrupt::TIMER_VECTOR as u32);
        write_mmio(APIC_INITIAL_COUNT, initial);
        TIMER_COUNT = 0;
        add_timer_raw(u64::MAX, -1, 0);
    }
}

pub fn tick() -> u64 {
    let enabled = interrupt::enabled();
    interrupt::disable();
    let value = unsafe { core::ptr::read_volatile(addr_of_mut!(TICK)) };
    if enabled {
        interrupt::enable();
    }
    value
}

/// 期限 `timeout` になったら `value` をメインへ送る。登録中は割り込みを止める。
pub fn add_timer(timeout: u64, value: i64) {
    add_timer_for(timeout, value, 0);
}

/// 期限が来たら、指定したタスクへ `value` を送る。
pub fn add_timer_for(timeout: u64, value: i64, task: u64) {
    let enabled = interrupt::enabled();
    interrupt::disable();
    unsafe {
        add_timer_raw(timeout, value, task);
    }
    if enabled {
        interrupt::enable();
    }
}

pub fn on_interrupt() {
    unsafe {
        let next = core::ptr::read_volatile(addr_of_mut!(TICK)).wrapping_add(1);
        core::ptr::write_volatile(addr_of_mut!(TICK), next);
        compiler_fence(Ordering::SeqCst);

        while TIMER_COUNT > 0 {
            let front = &TIMERS[0];
            if front.timeout > next || front.timeout == u64::MAX {
                break;
            }
            let value = front.value;
            let task = front.task;
            remove_front();
            if task == 0 {
                mainloop::on_timer(value);
            } else {
                mainloop::on_timer_for(task, value);
            }
        }
    }
}

unsafe fn add_timer_raw(timeout: u64, value: i64, task: u64) {
    if TIMER_COUNT >= MAX_TIMERS {
        return;
    }
    let mut index = 0;
    while index < TIMER_COUNT && TIMERS[index].timeout <= timeout {
        index += 1;
    }
    let mut i = TIMER_COUNT;
    while i > index {
        TIMERS[i] = TIMERS[i - 1];
        i -= 1;
    }
    TIMERS[index] = Timer {
        timeout,
        value,
        task,
    };
    TIMER_COUNT += 1;
}

unsafe fn remove_front() {
    if TIMER_COUNT == 0 {
        return;
    }
    let mut i = 0;
    while i + 1 < TIMER_COUNT {
        TIMERS[i] = TIMERS[i + 1];
        i += 1;
    }
    TIMER_COUNT -= 1;
}

unsafe fn read_mmio(addr: u64) -> u32 {
    core::ptr::read_volatile(addr as *const u32)
}

unsafe fn write_mmio(addr: u64, value: u32) {
    core::ptr::write_volatile(addr as *mut u32, value);
}
