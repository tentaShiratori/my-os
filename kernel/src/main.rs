//! カーネル。枠付きウィンドウを重ね、マウスで動かせるようにする。

#![no_std]
#![no_main]

extern crate alloc;

mod acpi;
mod app;
mod console;
mod fat;
mod font;
mod graphics;
mod heap;
mod interrupt;
mod kanji;
mod keyboard;
mod layer;
mod mainloop;
mod memory;
mod memory_map;
mod mouse;
mod paging;
mod pci;
mod pipe;
mod queue;
mod segment;
mod stack;
mod syscall;
mod task;
mod terminal;
mod timer;
mod tss;
mod window;
mod xhci;

use common::{FrameBufferConfig, MemoryMap, PixelColor, VolumeImage};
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
    volume: *const VolumeImage,
) -> ! {
    stack::switch_and_run(config, memory_map, rsdp, volume)
}

/// 専用スタック上で動く、本来のカーネル処理。
#[no_mangle]
pub extern "sysv64" fn kernel_main_new_stack(
    config: *const FrameBufferConfig,
    memory_map: *const MemoryMap,
    rsdp: *const u8,
    volume: *const VolumeImage,
) -> ! {
    interrupt::disable();
    initialize_kernel(config, memory_map, rsdp, volume);

    console::init();
    setup_layers();
    print_memory_map();
    pci::scan_all();
    print_pci_list();
    match fat::init(unsafe { volume_ref() }) {
        Ok(()) => printk!("FAT ready\n"),
        Err(message) => printk!("FAT error: {}\n", message),
    }
    kanji::init();
    print_acpi();
    printk!("APIC timer freq: {} Hz\n", timer::frequency());

    let (width, height) = graphics::screen_size();
    let cursor_id = mouse_layer_id();
    let mut cursor = MouseCursor::new(Vector2D::new(200, 160), cursor_id);
    layer::with_layers(|layers| {
        layers.move_to(cursor_id, 200, 160);
    });

    // 0.5 秒ごとにカーソルを点滅させる。1 tick は 10 ミリ秒。
    timer::add_timer(timer::tick() + 50, BLINK_TIMER);

    // マウスのレイヤを用意したあとで、最初のターミナルタスクを作る。
    task::init();
    task::new_task(idle_entry, 32 * 1024, 0);

    match pci::find_xhci() {
        Some(device) => match setup_mouse_with_interrupt(&device) {
            Ok(()) => printk!("xHCI interrupt ready. Move the mouse.\n"),
            Err(message) => printk!("xHCI error: {}\n", message),
        },
        None => printk!("xHCI controller not found\n"),
    }

    // アプリの syscall はこのタスクのスタックで動く。描画で足りるよう広めに取る。
    let terminal_task = task::new_task(terminal::task_entry, 64 * 1024, 1);
    terminal::set_task(terminal_task);
    terminal::bind_layer_task(terminal::layer_id(), terminal_task);
    terminal::start_live();

    interrupt::enable();

    let mut text = TextBox::new();
    let mut cursor_on = true;
    let mut prev_buttons = 0u8;
    let mut prev_mouse_x = cursor.pos.x;
    let mut prev_mouse_y = cursor.pos.y;
    draw_text_box(&text, cursor_on);

    loop {
        let message = mainloop::wait_for_message();
        match message {
            mainloop::Message::Mouse { dx, dy, buttons } => {
                cursor.on_report(dx as i32, dy as i32, buttons, width as i32, height as i32);
                terminal::sync_focus();
                // つかんで動かしているあいだは、アプリへマウスを送らない。
                if !cursor.dragging() {
                    send_mouse_to_app(
                        cursor.pos.x,
                        cursor.pos.y,
                        prev_mouse_x,
                        prev_mouse_y,
                        prev_buttons,
                        buttons,
                    );
                }
                prev_buttons = buttons;
                prev_mouse_x = cursor.pos.x;
                prev_mouse_y = cursor.pos.y;
            }
            mainloop::Message::Timer { value } => {
                if value == BLINK_TIMER {
                    cursor_on = !cursor_on;
                    draw_text_box(&text, cursor_on);
                    timer::add_timer(timer::tick() + 50, BLINK_TIMER);
                }
            }
            mainloop::Message::Key {
                ascii,
                keycode,
                modifier,
                press,
            } => {
                // F2 のキーコードは 59。押したときだけ、新しいターミナルを作る。
                if press && keycode == 59 {
                    terminal::spawn_windowed();
                }
                let active = active_layer();
                if active == Some(text_window_id()) {
                    if press {
                        text.input(ascii);
                        cursor_on = true;
                        draw_text_box(&text, cursor_on);
                    }
                } else if let Some(layer) = active {
                    // アクティブな窓にタスクが結びついていれば、そこへキーを送る。
                    let dest = terminal::task_for_layer(layer);
                    if dest != 0 {
                        task::send_message(
                            dest,
                            mainloop::Message::Key {
                                ascii,
                                keycode,
                                modifier,
                                press,
                            },
                        );
                    } else if press && ascii != 0 {
                        printk!("key {}\n", ascii as char);
                    }
                } else if press && ascii != 0 {
                    printk!("key {}\n", ascii as char);
                }
            }
            mainloop::Message::WindowOp { from, op } => {
                mainloop::run_window_op(op);
                terminal::sync_focus();
                task::send_message(from, mainloop::Message::Done);
            }
            mainloop::Message::Done => {}
            mainloop::Message::WindowClose { .. } => {}
            // マウスとアプリ用タイマは、窓の持ち主のタスクへ送る。メインでは使わない。
            mainloop::Message::MouseMove { .. }
            | mainloop::Message::MouseButton { .. }
            | mainloop::Message::WindowActive { .. } => {}
        }
    }
}

extern "C" fn idle_entry() {
    loop {
        // することが無いときは CPU を休ませる。
        interrupt::enable_and_halt();
    }
}

const BLINK_TIMER: i64 = 1;
const TEXT_MAX: usize = 18;

struct TextBox {
    chars: [u8; TEXT_MAX],
    len: usize,
}

impl TextBox {
    fn new() -> Self {
        Self {
            chars: [0; TEXT_MAX],
            len: 0,
        }
    }

    fn input(&mut self, ascii: u8) {
        if ascii == 0x08 {
            if self.len > 0 {
                self.len -= 1;
                self.chars[self.len] = 0;
            }
            return;
        }
        if ascii < 0x20 || ascii > 0x7e {
            return;
        }
        // 幅を超えたら、それ以上は足さない。
        if self.len >= TEXT_MAX {
            return;
        }
        self.chars[self.len] = ascii;
        self.len += 1;
    }

    fn as_str(&self) -> &str {
        unsafe { core::str::from_utf8_unchecked(&self.chars[..self.len]) }
    }
}

fn draw_text_box(text: &TextBox, cursor_on: bool) {
    let id = text_window_id();
    layer::with_layers(|layers| {
        let window = &mut layers.layer_mut(id).window;
        window.fill_rect(4, 24, 152, 24, window::rgb(0xffffff));
        window.write_string(
            8,
            28,
            text.as_str(),
            window::rgb(0x000000),
            Some(window::rgb(0xffffff)),
            &font::FONT_UNSCII_16,
        );
        if cursor_on {
            let x = 8 + (text.len as u32) * font::FONT_WIDTH;
            window.fill_rect(x, 28, 2, 16, window::rgb(0x000000));
        }
        layers.draw_id(id);
    });
}

static mut VOLUME: VolumeImage = VolumeImage {
    data: core::ptr::null(),
    bytes: 0,
};

unsafe fn volume_ref() -> &'static VolumeImage {
    &*core::ptr::addr_of!(VOLUME)
}

fn initialize_kernel(
    config: *const FrameBufferConfig,
    memory_map: *const MemoryMap,
    _rsdp: *const u8,
    volume: *const VolumeImage,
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
    // リング3の割り込みは、TSS の RSP0 をスタックに使う。
    tss::init();
    syscall::init();
    if !volume.is_null() {
        unsafe {
            VOLUME = *volume;
        }
    }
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
    if acpi::init(_rsdp).is_err() {
        // コンソールがまだ無いので、失敗はあとで表示する。
        unsafe {
            ACPI_FAILED = true;
        }
    }
    timer::init();
}

static mut ACPI_FAILED: bool = false;

fn print_acpi() {
    if unsafe { ACPI_FAILED } {
        printk!("ACPI error\n");
        return;
    }
    if let Some(info) = acpi::info() {
        printk!(
            "ACPI xsdt={:#x} fadt={:#x} pm_tmr={:#x}\n",
            info.xsdt_address,
            info.fadt_address,
            info.pm_tmr_blk
        );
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
static mut TEXT_WINDOW: usize = 0;
fn mouse_layer_id() -> usize {
    unsafe { MOUSE_LAYER }
}

fn main_window_id() -> usize {
    unsafe { MAIN_WINDOW }
}

fn text_window_id() -> usize {
    unsafe { TEXT_WINDOW }
}

/// アクティブなアプリへ、窓の左上から見たマウスの出来事を送る。
fn send_mouse_to_app(
    x: i32,
    y: i32,
    prev_x: i32,
    prev_y: i32,
    prev_buttons: u8,
    buttons: u8,
) {
    let Some(layer) = active_layer() else {
        return;
    };
    let dest = terminal::task_for_layer(layer);
    if dest == 0 {
        return;
    }
    let mut origin_x = 0;
    let mut origin_y = 0;
    layer::with_layers(|layers| {
        if layer < layers.len() {
            origin_x = layers.layer(layer).x;
            origin_y = layers.layer(layer).y;
        }
    });
    let local_x = x - origin_x;
    let local_y = y - origin_y;
    let dx = x - prev_x;
    let dy = y - prev_y;
    if dx != 0 || dy != 0 {
        task::send_message(
            dest,
            mainloop::Message::MouseMove {
                x: local_x,
                y: local_y,
                dx,
                dy,
                buttons,
            },
        );
    }
    let changed = prev_buttons ^ buttons;
    let mut bit = 0u8;
    while bit < 3 {
        let mask = 1u8 << bit;
        if changed & mask != 0 {
            task::send_message(
                dest,
                mainloop::Message::MouseButton {
                    x: local_x,
                    y: local_y,
                    press: if buttons & mask != 0 { 1 } else { 0 },
                    button: bit,
                },
            );
        }
        bit += 1;
    }
}

fn active_layer() -> Option<usize> {
    let mut active = None;
    layer::with_layers(|layers| {
        active = layers.active_id();
    });
    active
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
    window::draw_window(&mut main_window, "Hello Window", false);
    main_window.fill_rect(4, 24, 152, 40, window::rgb(0xffffff));

    let mut text_window = Window::new(160, 52, format);
    window::draw_window(&mut text_window, "Text Box", false);
    text_window.fill_rect(4, 24, 152, 24, window::rgb(0xffffff));

    let mut term_window = Window::new(terminal::WIDTH, terminal::HEIGHT, format);
    window::draw_window(&mut term_window, "MikanTerm", false);

    let cursor_window = mouse::make_cursor_window();

    layer::init();
    layer::with_layers(|layers| {
        layers.add(Layer::new(background, 0, 0));
        let console_id = layers.add(Layer::new(console_window, CONSOLE_X, CONSOLE_Y));
        let main_id = layers.add(Layer::new(main_window, 80, 72).with_title("Hello Window"));
        layers.set_draggable(main_id, true);
        let text_id = layers.add(Layer::new(text_window, 280, 200).with_title("Text Box"));
        layers.set_draggable(text_id, true);
        let term_id = layers.add(
            Layer::new(term_window, 100, 200).with_title("MikanTerm"),
        );
        layers.set_draggable(term_id, true);
        let mouse_id = layers.add(Layer::new(cursor_window, 200, 160));
        unsafe {
            MOUSE_LAYER = mouse_id;
            MAIN_WINDOW = main_id;
            TEXT_WINDOW = text_id;
        }
        layer::set_mouse_layer(mouse_id);
        terminal::set_layer(term_id);
        console::attach_window(console_id);
    });
    // ターミナルの初期描画は、割り込みを止めたまま行う。
    terminal::draw_initial();
    layer::with_layers(|layers| {
        // 起動直後からターミナルへ打てるように、MikanTerm を選んでおく。
        layers.activate_clicked(terminal::layer_id(), mouse_layer_id());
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
    let volume = unsafe { VOLUME };
    if !volume.data.is_null() && volume.bytes > 0 {
        let start = volume.data as u64;
        memory::reserve(start, start + volume.bytes as u64);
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
