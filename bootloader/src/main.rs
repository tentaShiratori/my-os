//! ブートローダ。画面に描画し、カーネルを読み込んで制御を渡す。
//!
//! ファームウェアは `/EFI/BOOT/BOOTX64.EFI` を実行する。
//! カーネルは同じディスクの `\kernel.elf` に置く。

#![no_std]
#![no_main]

mod console;
mod elf;
mod fs;

use common::{
    FrameBufferConfig, FrameBufferWriter, MemoryMap, PixelColor, PixelWriter, PIXEL_BGR,
    PIXEL_BLT_ONLY, PIXEL_RGB,
};
use console::Console;
use core::ffi::c_void;
use core::panic::PanicInfo;
use core::ptr;
use r_efi::efi;
use r_efi::protocols::graphics_output;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

fn halt() -> ! {
    loop {}
}

fn fail(console: &Console, message: &str) -> ! {
    console.write_ascii("ERROR: ");
    console.write_ascii(message);
    console.write_ascii("\r\n");
    halt();
}

#[no_mangle]
pub extern "efiapi" fn efi_main(
    image_handle: efi::Handle,
    system_table: *mut efi::SystemTable,
) -> efi::Status {
    let console = unsafe { Console::from_system_table(system_table) };
    console.write_ascii("Hello, my-os bootloader!\r\n");

    match unsafe { boot(image_handle, system_table, &console) } {
        Ok(()) => halt(),
        Err(message) => fail(&console, message),
    }
}

unsafe fn boot(
    image_handle: efi::Handle,
    system_table: *mut efi::SystemTable,
    console: &Console,
) -> Result<(), &'static str> {
    let boot_services = (*system_table).boot_services;
    if boot_services.is_null() {
        return Err("boot services is null");
    }

    let frame_buffer = open_frame_buffer(boot_services)?;
    if frame_buffer.pixel_format == PIXEL_BLT_ONLY
        || (frame_buffer.pixel_format != PIXEL_RGB && frame_buffer.pixel_format != PIXEL_BGR)
    {
        return Err("unsupported pixel format");
    }

    console.write_ascii("Drawing from bootloader...\r\n");
    let mut writer = FrameBufferWriter::from_config(frame_buffer).ok_or("unsupported pixel format")?;
    writer.fill_rect(40, 40, 280, 80, PixelColor::new(0, 200, 80));

    console.write_ascii("Loading kernel.elf...\r\n");
    let root = fs::open_root_dir(image_handle, boot_services)?;
    let mut kernel_name = fs::utf16_kernel_name();
    let (kernel_bytes, kernel_size) = fs::read_file(root, boot_services, &mut kernel_name)?;
    ((*root).close)(root);

    let entry = elf::load_kernel(boot_services, kernel_bytes, kernel_size)?;
    ((*boot_services).free_pool)(kernel_bytes as *mut c_void);

    console.write_ascii("Getting memory map...\r\n");
    let mut memory_map = obtain_memory_map(boot_services)?;

    console.write_ascii("Finding ACPI RSDP...\r\n");
    let rsdp = find_rsdp(system_table);

    console.write_ascii("Exiting boot services...\r\n");
    exit_boot_services(image_handle, boot_services, &mut memory_map)?;

    // ここから先はブートサービスも ConOut も使えない。
    // メモリマップのバッファは AllocatePool したまま残し、カーネルへ渡す。
    let kernel_main: extern "sysv64" fn(*const FrameBufferConfig, *const MemoryMap, *const u8) -> ! =
        core::mem::transmute(entry as usize);
    kernel_main(&frame_buffer, &memory_map, rsdp);
}

/// UEFI の設定テーブルから、ACPI の RSDP を探す。先に 2.0 を見る。
unsafe fn find_rsdp(system_table: *mut efi::SystemTable) -> *const u8 {
    let tables = (*system_table).configuration_table;
    let count = (*system_table).number_of_table_entries;
    if tables.is_null() {
        return ptr::null();
    }

    let mut acpi1: *const u8 = ptr::null();
    let mut i = 0usize;
    while i < count {
        let entry = &*tables.add(i);
        if guid_eq(&entry.vendor_guid, &efi::ACPI_20_TABLE_GUID) {
            return entry.vendor_table as *const u8;
        }
        if guid_eq(&entry.vendor_guid, &efi::ACPI_10_TABLE_GUID) {
            acpi1 = entry.vendor_table as *const u8;
        }
        i += 1;
    }
    acpi1
}

fn guid_eq(a: &efi::Guid, b: &efi::Guid) -> bool {
    a.as_bytes() == b.as_bytes()
}

unsafe fn open_frame_buffer(
    boot_services: *mut efi::BootServices,
) -> Result<FrameBufferConfig, &'static str> {
    let mut gop_ptr: *mut c_void = ptr::null_mut();
    let mut guid = graphics_output::PROTOCOL_GUID;
    let status =
        ((*boot_services).locate_protocol)(&mut guid, ptr::null_mut(), &mut gop_ptr);
    if status.is_error() || gop_ptr.is_null() {
        return Err("LocateProtocol GOP failed");
    }

    let gop = gop_ptr as *mut graphics_output::Protocol;
    let mode = (*gop).mode;
    if mode.is_null() || (*mode).info.is_null() {
        return Err("GOP mode is null");
    }

    let info = &*(*mode).info;
    Ok(FrameBufferConfig {
        frame_buffer: (*mode).frame_buffer_base as *mut u8,
        pixels_per_scan_line: info.pixels_per_scan_line,
        horizontal_resolution: info.horizontal_resolution,
        vertical_resolution: info.vertical_resolution,
        pixel_format: info.pixel_format,
    })
}

/// メモリマップ用のバッファを確保し、いまの内容を書き込む。
unsafe fn obtain_memory_map(
    boot_services: *mut efi::BootServices,
) -> Result<MemoryMap, &'static str> {
    let mut map_size = 0usize;
    let mut map_key = 0usize;
    let mut descriptor_size = 0usize;
    let mut descriptor_version = 0u32;

    let status = ((*boot_services).get_memory_map)(
        &mut map_size,
        ptr::null_mut(),
        &mut map_key,
        &mut descriptor_size,
        &mut descriptor_version,
    );
    if status != efi::Status::BUFFER_TOO_SMALL {
        return Err("GetMemoryMap size query failed");
    }

    map_size += descriptor_size.saturating_mul(8);
    let mut buffer: *mut c_void = ptr::null_mut();
    let status = ((*boot_services).allocate_pool)(efi::LOADER_DATA, map_size, &mut buffer);
    if status.is_error() || buffer.is_null() {
        return Err("AllocatePool for memory map failed");
    }

    let mut current_size = map_size;
    let status = ((*boot_services).get_memory_map)(
        &mut current_size,
        buffer as *mut efi::MemoryDescriptor,
        &mut map_key,
        &mut descriptor_size,
        &mut descriptor_version,
    );
    if status.is_error() {
        return Err("GetMemoryMap failed");
    }

    // bytes には、まず確保した容量を入れる。成功した ExitBootServices の直前に、実際のサイズへ更新する。
    let _ = current_size;
    Ok(MemoryMap {
        buffer: buffer as *const u8,
        bytes: map_size,
        descriptor_size,
    })
}

/// メモリマップを取り直しながら ExitBootServices を呼ぶ。
/// マップキーが古いと失敗するので、成功するまで繰り返す。
unsafe fn exit_boot_services(
    image_handle: efi::Handle,
    boot_services: *mut efi::BootServices,
    memory_map: &mut MemoryMap,
) -> Result<(), &'static str> {
    let mut map_key = 0usize;
    let mut descriptor_size = memory_map.descriptor_size;
    let mut descriptor_version = 0u32;
    let capacity = memory_map.bytes;

    // ExitBootServices の直前にマップを取り、そのキーを渡す。
    for _ in 0..8 {
        let mut current_size = capacity;
        let status = ((*boot_services).get_memory_map)(
            &mut current_size,
            memory_map.buffer as *mut efi::MemoryDescriptor,
            &mut map_key,
            &mut descriptor_size,
            &mut descriptor_version,
        );
        if status.is_error() {
            return Err("GetMemoryMap failed");
        }

        let status = ((*boot_services).exit_boot_services)(image_handle, map_key);
        if !status.is_error() {
            // 成功したときの実際のサイズをカーネルへ渡す。
            memory_map.bytes = current_size;
            memory_map.descriptor_size = descriptor_size;
            return Ok(());
        }
    }

    Err("ExitBootServices failed")
}
