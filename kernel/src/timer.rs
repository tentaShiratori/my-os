//! Local APIC タイマと、期限つきの論理タイマ。
//!
//! APIC タイマは一定間隔で割り込みを出す。割り込みのたびに tick を 1 増やす。
//! 論理タイマは「この tick になったら、この値をメインへ知らせる」という約束。
//! 期限が近い順に並べ、番兵として期限が最大のものを1つ置いておく。

use crate::interrupt;
use crate::mainloop;
use core::ptr::addr_of_mut;
use core::sync::atomic::{compiler_fence, Ordering};

const APIC_LVT_TIMER: u64 = 0xfee0_0320;
const APIC_INITIAL_COUNT: u64 = 0xfee0_0380;
const APIC_DIVIDE: u64 = 0xfee0_03e0;

/// 分周 1。
const DIVIDE_1: u32 = 0b1011;
/// 周期割り込み。第11章ではまだ周波数を測っていないので、この初期カウントで回す。
const INITIAL_COUNT: u32 = 0x1000_0000;

const MAX_TIMERS: usize = 32;

#[derive(Clone, Copy)]
struct Timer {
    timeout: u64,
    value: i64,
}

static mut TICK: u64 = 0;
static mut TIMERS: [Timer; MAX_TIMERS] = [Timer {
    timeout: 0,
    value: 0,
}; MAX_TIMERS];
static mut TIMER_COUNT: usize = 0;

/// 周期タイマを始める。割り込み番号は 0x41。
pub fn init() {
    unsafe {
        write_mmio(APIC_DIVIDE, DIVIDE_1);
        // ビット17が周期モード。割り込み番号は下位8ビット。
        write_mmio(APIC_LVT_TIMER, (1 << 17) | interrupt::TIMER_VECTOR as u32);
        write_mmio(APIC_INITIAL_COUNT, INITIAL_COUNT);

        TIMER_COUNT = 0;
        add_timer_raw(u64::MAX, -1);
    }
}

/// いまの tick。割り込みの途中で半分だけ読まないように、読むあいだ割り込みを止める。
pub fn tick() -> u64 {
    let enabled = interrupt::enabled();
    interrupt::disable();
    let value = unsafe { core::ptr::read_volatile(addr_of_mut!(TICK)) };
    if enabled {
        interrupt::enable();
    }
    value
}

/// 期限 `timeout` になったら `value` をメインへ送る。
pub fn add_timer(timeout: u64, value: i64) {
    let enabled = interrupt::enabled();
    interrupt::disable();
    unsafe {
        add_timer_raw(timeout, value);
    }
    if enabled {
        interrupt::enable();
    }
}

/// 割り込みのたびに呼ばれる。最後に必ず EOI を送るのは呼び出し側。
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
            remove_front();
            mainloop::on_timer(value);
        }
    }
}

unsafe fn add_timer_raw(timeout: u64, value: i64) {
    if TIMER_COUNT >= MAX_TIMERS {
        return;
    }
    let mut index = 0;
    while index < TIMER_COUNT && TIMERS[index].timeout <= timeout {
        index += 1;
    }
    let mut i = TIMER_COUNT;
    while i > index {
        TIMERS[i] = Timer {
            timeout: TIMERS[i - 1].timeout,
            value: TIMERS[i - 1].value,
        };
        i -= 1;
    }
    TIMERS[index] = Timer { timeout, value };
    TIMER_COUNT += 1;
}

unsafe fn remove_front() {
    if TIMER_COUNT == 0 {
        return;
    }
    let mut i = 0;
    while i + 1 < TIMER_COUNT {
        TIMERS[i] = Timer {
            timeout: TIMERS[i + 1].timeout,
            value: TIMERS[i + 1].value,
        };
        i += 1;
    }
    TIMER_COUNT -= 1;
}

unsafe fn write_mmio(addr: u64, value: u32) {
    core::ptr::write_volatile(addr as *mut u32, value);
}
