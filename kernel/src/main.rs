//! カーネル。デスクトップを描き、割り込みで USB マウスを受け取ってカーソルを動かす。

#![no_std]
#![no_main]

mod console;
mod font;
mod graphics;
mod interrupt;
mod mainloop;
mod mouse;
mod pci;
mod queue;
mod xhci;

use common::{FrameBufferConfig, MemoryMap, PixelColor};
use console::LogLevel;
use core::fmt::{self, Write};
use core::panic::PanicInfo;
use font::write_string;
use mouse::{MouseCursor, Vector2D};

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    printk!("PANIC: {}\n", info);
    loop {}
}

struct LineBuf {
    bytes: [u8; 80],
    len: usize,
}

impl Write for LineBuf {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for byte in s.bytes() {
            if self.len < self.bytes.len() {
                self.bytes[self.len] = byte;
                self.len += 1;
            }
        }
        Ok(())
    }
}

/// カーネルの入口。ブートローダが System V AMD64 ABI で呼び出す。
#[no_mangle]
pub extern "sysv64" fn kernel_main(
    config: *const FrameBufferConfig,
    memory_map: *const MemoryMap,
) -> ! {
    interrupt::disable();

    if config.is_null() {
        loop {}
    }

    let config = unsafe { *config };
    if !graphics::init(config) {
        loop {}
    }

    graphics::draw_desktop();
    let _ = memory_map;

    pci::scan_all();
    draw_pci_list();

    let (width, height) = graphics::screen_size();
    let mut cursor = MouseCursor::new(Vector2D::new(200, 160), graphics::DESKTOP);
    cursor.draw();

    match pci::find_xhci() {
        Some(device) => match setup_mouse_with_interrupt(&device) {
            Ok(()) => write_string(
                8,
                8,
                "xHCI interrupt ready. Move the mouse.",
                PixelColor::new(255, 255, 255),
                &font::FONT_UNSCII_16,
            ),
            Err(message) => write_string(
                8,
                8,
                message,
                PixelColor::new(255, 80, 80),
                &font::FONT_UNSCII_16,
            ),
        },
        None => write_string(
            8,
            8,
            "xHCI controller not found",
            PixelColor::new(255, 80, 80),
            &font::FONT_UNSCII_16,
        ),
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

    // 第7章では、UEFI が残した CS を IDT に書く。
    interrupt::init(interrupt::current_cs());

    let apic_id = interrupt::local_apic_id();
    pci::configure_msi_fixed(device, apic_id, interrupt::XHCI_VECTOR)?;

    if let Some(xhc) = xhci::controller() {
        xhc.enable_interrupt();
    }
    Ok(())
}

fn draw_pci_list() {
    write_string(
        8,
        32,
        "PCI devices:",
        PixelColor::new(255, 255, 255),
        &font::FONT_UNSCII_16,
    );

    let mut y = 52u32;
    for device in pci::devices() {
        let mut line = LineBuf {
            bytes: [0; 80],
            len: 0,
        };
        let _ = write!(
            line,
            "{:02x}:{:02x}.{} vendor={:04x} class={:06x}",
            device.bus,
            device.device,
            device.function,
            device.vendor_id,
            device.class_code
        );
        if let Ok(text) = core::str::from_utf8(&line.bytes[..line.len]) {
            write_string(
                8,
                y,
                text,
                PixelColor::new(230, 230, 230),
                &font::FONT_UNSCII_16,
            );
        }
        y += 16;
        if y > 360 {
            break;
        }
    }

    let _ = LogLevel::Info;
}
