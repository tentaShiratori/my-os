//! カーネル。メモリマップを読み、自分のスタックとページテーブルを用意してからマウスを動かす。

#![no_std]
#![no_main]

mod console;
mod font;
mod graphics;
mod interrupt;
mod mainloop;
mod memory;
mod memory_map;
mod mouse;
mod paging;
mod pci;
mod queue;
mod segment;
mod stack;
mod xhci;

use common::{FrameBufferConfig, MemoryMap, PixelColor};
use core::panic::PanicInfo;
use font::write_string;
use mouse::{MouseCursor, Vector2D};

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    printk!("PANIC: {}\n", info);
    loop {}
}

extern "C" {
    static kernel_start: u8;
    static kernel_end: u8;
}

/// カーネルの入口。最初に専用スタックへ切り替える。
#[no_mangle]
pub extern "sysv64" fn kernel_main(
    config: *const FrameBufferConfig,
    memory_map: *const MemoryMap,
) -> ! {
    stack::switch_and_run(config, memory_map)
}

/// 専用スタック上で動く、本来のカーネル処理。
#[no_mangle]
pub extern "sysv64" fn kernel_main_new_stack(
    config: *const FrameBufferConfig,
    memory_map: *const MemoryMap,
) -> ! {
    interrupt::disable();

    if config.is_null() || memory_map.is_null() {
        loop {}
    }

    let config = unsafe { *config };
    if !graphics::init(config) {
        loop {}
    }
    let boot_map = unsafe { *memory_map };
    if memory_map::copy_from_boot(&boot_map).is_err() {
        write_string(
            8,
            8,
            "failed to copy memory map",
            PixelColor::new(255, 80, 80),
            &font::FONT_UNSCII_16,
        );
        loop {}
    }

    segment::init();
    // GDT を入れ替えたので、UEFI の IDT はもう使えない。先に自分の IDT を入れる。
    interrupt::init(segment::KERNEL_CS);
    paging::init_identity();
    memory::init();
    reserve_used_regions(&boot_map);

    graphics::draw_desktop();
    console::init();
    print_memory_map();

    pci::scan_all();
    print_pci_list();

    let (width, height) = graphics::screen_size();
    let mut cursor = MouseCursor::new(Vector2D::new(200, 160), graphics::DESKTOP);
    cursor.draw();

    match pci::find_xhci() {
        Some(device) => match setup_mouse_with_interrupt(&device) {
            Ok(()) => printk!("xHCI interrupt ready. Move the mouse.\n"),
            Err(message) => printk!("xHCI error: {}\n", message),
        },
        None => printk!("xHCI controller not found\n"),
    }

    interrupt::enable();

    loop {
        let message = mainloop::wait_for_message();
        cursor.move_by(
            message.dx as i32,
            message.dy as i32,
            width as i32,
            height as i32,
        );
    }
}

fn setup_mouse_with_interrupt(device: &pci::PciDevice) -> Result<(), &'static str> {
    xhci::init_from_pci(device)?;

    let apic_id = interrupt::local_apic_id();
    pci::configure_msi_fixed(device, apic_id, interrupt::XHCI_VECTOR)?;

    if let Some(xhc) = xhci::controller() {
        xhc.enable_interrupt();
    }
    Ok(())
}

fn reserve_used_regions(boot_map: &MemoryMap) {
    // 先頭 1MiB はファームウェアなどが使う。
    memory::reserve(0, 0x10_0000);

    let start = core::ptr::addr_of!(kernel_start) as u64;
    let end = core::ptr::addr_of!(kernel_end) as u64;
    memory::reserve(start, end);

    let (stack_start, stack_end) = stack::range();
    memory::reserve(stack_start, stack_end);

    let (page_start, page_end) = paging::table_range();
    memory::reserve(page_start, page_end);

    let (map_start, map_end) = memory_map::buffer_range();
    memory::reserve(map_start, map_end);

    let (bitmap_start, bitmap_end) = memory::bitmap_range();
    memory::reserve(bitmap_start, bitmap_end);

    if !boot_map.buffer.is_null() {
        let start = boot_map.buffer as u64;
        memory::reserve(start, start + boot_map.bytes as u64);
    }
}

fn print_memory_map() {
    printk!(
        "memory map: bytes={} desc_size={} count={}\n",
        memory_map::bytes(),
        memory_map::descriptor_size(),
        memory_map::descriptor_count()
    );

    let mut i = 0;
    while i < memory_map::descriptor_count() {
        if let Some(desc) = memory_map::descriptor(i) {
            printk!(
                "{:02} {:<16} start={:#x} pages={}\n",
                i,
                memory_map::type_name(desc.type_),
                desc.physical_start,
                desc.number_of_pages
            );
        }
        i += 1;
        if i >= 12 {
            printk!("...\n");
            break;
        }
    }

    match memory::allocate(1) {
        Ok(addr) => {
            printk!("allocated frame at {:#x}\n", addr);
            memory::free(addr, 1);
        }
        Err(message) => printk!("allocate failed: {}\n", message),
    }
    printk!("free frames: {}\n", memory::available_frames());
}

fn print_pci_list() {
    printk!("PCI devices:\n");
    for device in pci::devices() {
        printk!(
            "{:02x}:{:02x}.{} vendor={:04x} class={:06x}\n",
            device.bus,
            device.device,
            device.function,
            device.vendor_id,
            device.class_code
        );
    }
}
