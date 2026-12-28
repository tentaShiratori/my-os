//! UEFI からメモリマップを取得し、起動ディスク上のファイルへ保存する。

use core::ffi::c_void;
use core::ptr;
use r_efi::efi;
use r_efi::protocols::file;
use r_efi::protocols::loaded_image;
use r_efi::protocols::simple_file_system;

/// 取得したメモリマップ。バッファは Boot Services の AllocatePool で確保する。
struct MemoryMap {
    buffer: *mut u8,
    map_size: usize,
    descriptor_size: usize,
    descriptor_version: u32,
    map_key: usize,
}

impl MemoryMap {
    fn entry_count(&self) -> usize {
        if self.descriptor_size == 0 {
            0
        } else {
            self.map_size / self.descriptor_size
        }
    }

    unsafe fn descriptor(&self, index: usize) -> &efi::MemoryDescriptor {
        let ptr = self.buffer.add(index * self.descriptor_size) as *const efi::MemoryDescriptor;
        &*ptr
    }
}

/// メモリマップを取得して `\memmap` に書き、エントリ数を返す。
///
/// # Safety
///
/// `image_handle` と `system_table` は `efi_main` の引数であること。
pub unsafe fn save_to_file(
    image_handle: efi::Handle,
    system_table: *mut efi::SystemTable,
) -> Result<usize, &'static str> {
    let boot_services = (*system_table).boot_services;
    if boot_services.is_null() {
        return Err("boot services is null");
    }

    let memory_map = get_memory_map(boot_services)?;
    let root = open_root_dir(image_handle, boot_services)?;
    write_memory_map_file(root, &memory_map)?;
    ((*root).close)(root);

    Ok(memory_map.entry_count())
}

unsafe fn get_memory_map(boot_services: *mut efi::BootServices) -> Result<MemoryMap, &'static str> {
    let mut map_size = 0usize;
    let mut map_key = 0usize;
    let mut descriptor_size = 0usize;
    let mut descriptor_version = 0u32;

    // 最初はバッファなしで呼び、必要な大きさを教えてもらう。
    let status = ((*boot_services).get_memory_map)(
        &mut map_size,
        ptr::null_mut(),
        &mut map_key,
        &mut descriptor_size,
        &mut descriptor_version,
    );
    if status != efi::Status::BUFFER_TOO_SMALL {
        return Err("GetMemoryMap did not return BUFFER_TOO_SMALL");
    }

    // このあと AllocatePool するとマップが少し増えることがあるので、余裕を足す。
    map_size += descriptor_size.saturating_mul(8);

    let mut buffer: *mut c_void = ptr::null_mut();
    let status = ((*boot_services).allocate_pool)(efi::LOADER_DATA, map_size, &mut buffer);
    if status.is_error() || buffer.is_null() {
        return Err("AllocatePool failed");
    }

    let status = ((*boot_services).get_memory_map)(
        &mut map_size,
        buffer as *mut efi::MemoryDescriptor,
        &mut map_key,
        &mut descriptor_size,
        &mut descriptor_version,
    );
    if status.is_error() {
        ((*boot_services).free_pool)(buffer);
        return Err("GetMemoryMap failed");
    }

    Ok(MemoryMap {
        buffer: buffer as *mut u8,
        map_size,
        descriptor_size,
        descriptor_version,
        map_key,
    })
}

/// このアプリが載っているディスクのルートディレクトリを開く。
unsafe fn open_root_dir(
    image_handle: efi::Handle,
    boot_services: *mut efi::BootServices,
) -> Result<*mut file::Protocol, &'static str> {
    let mut loaded_image_ptr: *mut c_void = ptr::null_mut();
    let mut guid = loaded_image::PROTOCOL_GUID;
    let status = ((*boot_services).handle_protocol)(
        image_handle,
        &mut guid,
        &mut loaded_image_ptr,
    );
    if status.is_error() || loaded_image_ptr.is_null() {
        return Err("HandleProtocol LoadedImage failed");
    }
    let loaded_image = loaded_image_ptr as *mut loaded_image::Protocol;

    let mut file_system_ptr: *mut c_void = ptr::null_mut();
    let mut guid = simple_file_system::PROTOCOL_GUID;
    let status = ((*boot_services).handle_protocol)(
        (*loaded_image).device_handle,
        &mut guid,
        &mut file_system_ptr,
    );
    if status.is_error() || file_system_ptr.is_null() {
        return Err("HandleProtocol SimpleFileSystem failed");
    }
    let file_system = file_system_ptr as *mut simple_file_system::Protocol;

    let mut root: *mut file::Protocol = ptr::null_mut();
    let status = ((*file_system).open_volume)(file_system, &mut root);
    if status.is_error() || root.is_null() {
        return Err("OpenVolume failed");
    }

    Ok(root)
}

unsafe fn write_memory_map_file(
    root: *mut file::Protocol,
    memory_map: &MemoryMap,
) -> Result<(), &'static str> {
    // 既存ファイルがあれば消してから作り直す。
    let mut existing: *mut file::Protocol = ptr::null_mut();
    let mut name = utf16_memmap_name();
    let status = ((*root).open)(
        root,
        &mut existing,
        name.as_mut_ptr(),
        file::MODE_READ | file::MODE_WRITE,
        0,
    );
    if !status.is_error() && !existing.is_null() {
        ((*existing).delete)(existing);
    }

    let mut file_handle: *mut file::Protocol = ptr::null_mut();
    let mut name = utf16_memmap_name();
    let status = ((*root).open)(
        root,
        &mut file_handle,
        name.as_mut_ptr(),
        file::MODE_READ | file::MODE_WRITE | file::MODE_CREATE,
        0,
    );
    if status.is_error() || file_handle.is_null() {
        return Err("Open memmap file failed");
    }

    let mut writer = FileWriter {
        file: file_handle,
    };

    writer.write_str("Index, Type, Type(name), PhysicalStart, NumberOfPages, Attribute\n")?;
    writer.write_str("# descriptor_size=")?;
    writer.write_usize(memory_map.descriptor_size)?;
    writer.write_str(" descriptor_version=")?;
    writer.write_usize(memory_map.descriptor_version as usize)?;
    writer.write_str(" map_key=")?;
    writer.write_usize(memory_map.map_key)?;
    writer.write_str("\n")?;

    for index in 0..memory_map.entry_count() {
        let desc = memory_map.descriptor(index);
        writer.write_usize(index)?;
        writer.write_str(", ")?;
        writer.write_usize(desc.r#type as usize)?;
        writer.write_str(", ")?;
        writer.write_str(memory_type_name(desc.r#type))?;
        writer.write_str(", ")?;
        writer.write_hex_u64(desc.physical_start)?;
        writer.write_str(", ")?;
        writer.write_u64(desc.number_of_pages)?;
        writer.write_str(", ")?;
        writer.write_hex_u64(desc.attribute)?;
        writer.write_str("\n")?;
    }

    ((*file_handle).flush)(file_handle);
    ((*file_handle).close)(file_handle);
    Ok(())
}

fn utf16_memmap_name() -> [u16; 8] {
    // "\memmap" を UTF-16 で表す。末尾は 0。
    [
        b'\\' as u16,
        b'm' as u16,
        b'e' as u16,
        b'm' as u16,
        b'm' as u16,
        b'a' as u16,
        b'p' as u16,
        0,
    ]
}

fn memory_type_name(memory_type: u32) -> &'static str {
    match memory_type {
        efi::RESERVED_MEMORY_TYPE => "EfiReservedMemoryType",
        efi::LOADER_CODE => "EfiLoaderCode",
        efi::LOADER_DATA => "EfiLoaderData",
        efi::BOOT_SERVICES_CODE => "EfiBootServicesCode",
        efi::BOOT_SERVICES_DATA => "EfiBootServicesData",
        efi::RUNTIME_SERVICES_CODE => "EfiRuntimeServicesCode",
        efi::RUNTIME_SERVICES_DATA => "EfiRuntimeServicesData",
        efi::CONVENTIONAL_MEMORY => "EfiConventionalMemory",
        efi::UNUSABLE_MEMORY => "EfiUnusableMemory",
        efi::ACPI_RECLAIM_MEMORY => "EfiACPIReclaimMemory",
        efi::ACPI_MEMORY_NVS => "EfiACPIMemoryNVS",
        efi::MEMORY_MAPPED_IO => "EfiMemoryMappedIO",
        efi::MEMORY_MAPPED_IO_PORT_SPACE => "EfiMemoryMappedIOPortSpace",
        efi::PAL_CODE => "EfiPalCode",
        efi::PERSISTENT_MEMORY => "EfiPersistentMemory",
        efi::UNACCEPTED_MEMORY_TYPE => "EfiUnacceptedMemoryType",
        _ => "Unknown",
    }
}

struct FileWriter {
    file: *mut file::Protocol,
}

impl FileWriter {
    unsafe fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), &'static str> {
        let mut size = bytes.len();
        let status = ((*self.file).write)(self.file, &mut size, bytes.as_ptr() as *mut c_void);
        if status.is_error() || size != bytes.len() {
            return Err("File write failed");
        }
        Ok(())
    }

    unsafe fn write_str(&mut self, text: &str) -> Result<(), &'static str> {
        self.write_bytes(text.as_bytes())
    }

    unsafe fn write_usize(&mut self, value: usize) -> Result<(), &'static str> {
        self.write_u64(value as u64)
    }

    unsafe fn write_u64(&mut self, mut value: u64) -> Result<(), &'static str> {
        if value == 0 {
            return self.write_str("0");
        }

        let mut digits = [0u8; 20];
        let mut count = 0;
        while value > 0 {
            digits[count] = b'0' + (value % 10) as u8;
            value /= 10;
            count += 1;
        }

        let mut text = [0u8; 20];
        for i in 0..count {
            text[i] = digits[count - 1 - i];
        }
        self.write_bytes(&text[..count])
    }

    unsafe fn write_hex_u64(&mut self, value: u64) -> Result<(), &'static str> {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut text = [0u8; 18];
        text[0] = b'0';
        text[1] = b'x';
        for i in 0..16 {
            let shift = (15 - i) * 4;
            text[2 + i] = HEX[((value >> shift) & 0xF) as usize];
        }
        self.write_bytes(&text)
    }
}
