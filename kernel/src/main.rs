//! カーネル。枠付きウィンドウを重ね、マウスで動かせるようにする。

#![no_std]
#![no_main]

extern crate alloc;

mod acpi;
mod console;
mod font;
mod graphics;
mod heap;
mod interrupt;
mod layer;
mod mainloop;
mod memory;
mod memory_map;
mod mouse;
mod paging;
mod pci;
mod queue;
mod segment;
mod stack;
mod timer;
mod window;
mod xhci;

use common::{FrameBufferConfig, MemoryMap, PixelColor};
use core::panic::PanicInfo;
use font::write_string;
use layer::Layer;
use mouse::{MouseCursor, Vector2D};
use window::Window;

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    printk!("PANIC: {}\n", info);
    loop {}
}

extern "C" {
    static kernel_start: u8;
    static kernel_end: u8;
}

const CONSOLE_X: i32 = 0;
const CONSOLE_Y: i32 = 0;

/// カーネルの入口。最初に専用スタックへ切り替える。
#[no_mangle]
pub extern "sysv64" fn kernel_main(
    config: *const FrameBufferConfig,
    memory_map: *const MemoryMap,
    rsdp: *const u8,
) -> ! {
    stack::switch_and_run(config, memory_map, rsdp)
}

/// 専用スタック上で動く、本来のカーネル処理。
#[no_mangle]
pub extern "sysv64" fn kernel_main_new_stack(
    config: *const FrameBufferConfig,
    memory_map: *const MemoryMap,
    rsdp: *const u8,
) -> ! {
    interrupt::disable();
    initialize_kernel(config, memory_map, rsdp);

    console::init();
    setup_layers();
    print_memory_map();
    pci::scan_all();
    print_pci_list();
    print_rsdp(rsdp);

    let (width, height) = graphics::screen_size();
    let cursor_id = mouse_layer_id();
    let mut cursor = MouseCursor::new(Vector2D::new(200, 160), cursor_id);
    layer::with_layers(|layers| {
        layers.move_to(cursor_id, 200, 160);
    });

    match pci::find_xhci() {
        Some(device) => match setup_mouse_with_interrupt(&device) {
            Ok(()) => printk!("xHCI interrupt ready. Move the mouse.\n"),
            Err(message) => printk!("xHCI error: {}\n", message),
        },
        None => printk!("xHCI controller not found\n"),
    }

    // 確認用。200 tick のタイマは通知のたびに値を 1 増やして再登録する。
    // 600 tick のタイマは一度だけ通知する。
    timer::add_timer(timer::tick() + 200, 1);
    timer::add_timer(timer::tick() + 600, 600);

    interrupt::enable();

    let mut count = 0u64;
    loop {
        let message = mainloop::wait_for_message();
        match message {
            mainloop::Message::Mouse { dx, dy, buttons } => {
                cursor.on_report(dx as i32, dy as i32, buttons, width as i32, height as i32);
            }
            mainloop::Message::Timer { value } => {
                if value == 600 {
                    printk!("timer timeout 600\n");
                } else {
                    printk!("timer timeout value={}\n", value);
                    timer::add_timer(timer::tick() + 200, value + 1);
                }
                count = count.wrapping_add(1);
                draw_counter(count);
            }
        }
    }
}

fn initialize_kernel(
    config: *const FrameBufferConfig,
    memory_map: *const MemoryMap,
    _rsdp: *const u8,
) {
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
    interrupt::init(segment::KERNEL_CS);
    paging::init_identity();
    memory::init();
    reserve_used_regions(&boot_map);

    if heap::init().is_err() {
        write_string(
            8,
            8,
            "failed to init heap",
            PixelColor::new(255, 80, 80),
            &font::FONT_UNSCII_16,
        );
        loop {}
    }
    graphics::init_back_buffer();
    timer::init();
}

fn print_rsdp(rsdp: *const u8) {
    match acpi::read_rsdp(rsdp) {
        Ok(info) => printk!("RSDP ok xsdt={:#x}\n", info.xsdt_address),
        Err(message) => printk!("RSDP error: {}\n", message),
    }
}

fn draw_counter(count: u64) {
    let id = main_window_id();
    let mut buf = [0u8; 20];
    let text = format_u64(count, &mut buf);
    layer::with_layers(|layers| {
        let window = &mut layers.layer_mut(id).window;
        window.fill_rect(24, 28, 8 * 20, 16, window::rgb(0xffffff));
        window.write_string(
            24,
            28,
            text,
            window::rgb(0x000000),
            Some(window::rgb(0xffffff)),
            &font::FONT_UNSCII_16,
        );
        layers.draw_id(id);
    });
}

fn format_u64(mut value: u64, buf: &mut [u8; 20]) -> &str {
    if value == 0 {
        buf[0] = b'0';
        return unsafe { core::str::from_utf8_unchecked(&buf[..1]) };
    }
    let mut i = 20;
    while value > 0 {
        i -= 1;
        buf[i] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    unsafe { core::str::from_utf8_unchecked(&buf[i..]) }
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

static mut MOUSE_LAYER: usize = 0;
static mut MAIN_WINDOW: usize = 0;

fn mouse_layer_id() -> usize {
    unsafe { MOUSE_LAYER }
}

fn main_window_id() -> usize {
    unsafe { MAIN_WINDOW }
}

fn setup_layers() {
    let (screen_w, screen_h) = graphics::screen_size();
    let format = graphics::pixel_format();

    let mut background = Window::new(screen_w, screen_h, format);
    draw_desktop_on(&mut background);

    let console_w = (console::COLUMNS as u32) * font::FONT_WIDTH;
    let console_h = (console::ROWS as u32) * font::FONT_HEIGHT;
    let mut console_window = Window::new(console_w, console_h, format);
    console_window.fill(PixelColor::new(0, 0, 0));

    let mut main_window = Window::new(160, 68, format);
    window::draw_window(&mut main_window, "Hello Window");
    main_window.fill_rect(8, 28, 144, 32, window::rgb(0xffffff));

    let cursor_window = mouse::make_cursor_window();

    layer::init();
    layer::with_layers(|layers| {
        layers.add(Layer::new(background, 0, 0));
        let console_id = layers.add(Layer::new(console_window, CONSOLE_X, CONSOLE_Y));
        let main_id = layers.add(Layer::new(main_window, 80, 72));
        layers.set_draggable(main_id, true);
        let mouse_id = layers.add(Layer::new(cursor_window, 200, 160));
        unsafe {
            MOUSE_LAYER = mouse_id;
            MAIN_WINDOW = main_id;
        }
        console::attach_window(console_id);
        layers.draw_all();
    });
}

fn draw_desktop_on(window: &mut Window) {
    use common::PixelWriter;
    let width = window.width();
    let height = window.height();
    window.fill(graphics::DESKTOP);
    let bar_top = height.saturating_sub(graphics::TASKBAR_HEIGHT);
    window.fill_rect(0, bar_top, width, graphics::TASKBAR_HEIGHT, graphics::TASKBAR);
    // 枠線
    window.fill_rect(0, bar_top, width, 1, PixelColor::new(80, 80, 80));
    window.fill_rect(0, height.saturating_sub(1), width, 1, PixelColor::new(80, 80, 80));
    window.fill_rect(0, bar_top, 1, graphics::TASKBAR_HEIGHT, PixelColor::new(80, 80, 80));
    window.fill_rect(
        width.saturating_sub(1),
        bar_top,
        1,
        graphics::TASKBAR_HEIGHT,
        PixelColor::new(80, 80, 80),
    );
    window.fill_rect(8, bar_top + 8, 80, 24, PixelColor::new(70, 70, 70));
}

fn reserve_used_regions(boot_map: &MemoryMap) {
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
        if i >= 8 {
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

    let (heap_start, heap_end) = heap::heap_range();
    printk!(
        "heap: {:#x}..{:#x} ({} MiB)\n",
        heap_start,
        heap_end,
        heap::HEAP_BYTES / (1024 * 1024)
    );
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
