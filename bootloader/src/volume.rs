//! 起動ディスクの中身を、カーネルへ渡すために読む。
//!
//! 先に `\fat_disk` というファイルを探す。無ければ、起動に使ったディスクを
//! Block I/O で先頭から読む。読む上限は 32MiB。

use common::VolumeImage;
use core::ffi::c_void;
use core::ptr;
use r_efi::efi;
use r_efi::protocols::block_io;
use r_efi::protocols::file;
use r_efi::protocols::loaded_image;

const MAX_BYTES: usize = 32 * 1024 * 1024;

/// ボリュームを読み、AllocatePool したバッファを返す。
///
/// # Safety
///
/// `image_handle` と `boot_services` が有効であること。
pub unsafe fn load_volume(
    image_handle: efi::Handle,
    boot_services: *mut efi::BootServices,
    root: *mut file::Protocol,
) -> Result<VolumeImage, &'static str> {
    if let Ok(image) = read_fat_disk_file(root, boot_services) {
        return Ok(image);
    }
    read_boot_disk(image_handle, boot_services)
}

unsafe fn read_fat_disk_file(
    root: *mut file::Protocol,
    boot_services: *mut efi::BootServices,
) -> Result<VolumeImage, &'static str> {
    let mut name = utf16_fat_disk();
    let mut file_handle: *mut file::Protocol = ptr::null_mut();
    let status = ((*root).open)(
        root,
        &mut file_handle,
        name.as_mut_ptr(),
        file::MODE_READ,
        0,
    );
    if status.is_error() || file_handle.is_null() {
        return Err("fat_disk not found");
    }
    let size = file_size(file_handle)?;
    let read_size = if size > MAX_BYTES { MAX_BYTES } else { size };
    let buffer = alloc_bytes(boot_services, read_size)?;
    let mut got = read_size;
    let status = ((*file_handle).read)(file_handle, &mut got, buffer as *mut c_void);
    ((*file_handle).close)(file_handle);
    if status.is_error() {
        return Err("read fat_disk failed");
    }
    Ok(VolumeImage {
        data: buffer,
        bytes: got,
    })
}

unsafe fn read_boot_disk(
    image_handle: efi::Handle,
    boot_services: *mut efi::BootServices,
) -> Result<VolumeImage, &'static str> {
    let device = boot_device(image_handle, boot_services)?;
    let mut block_ptr: *mut c_void = ptr::null_mut();
    let mut guid = block_io::PROTOCOL_GUID;
    let status =
        ((*boot_services).handle_protocol)(device, &mut guid, &mut block_ptr);
    if status.is_error() || block_ptr.is_null() {
        return Err("BlockIo not found");
    }
    let block = block_ptr as *mut block_io::Protocol;
    let media = (*block).media;
    if media.is_null() || !(*media).media_present {
        return Err("boot media is missing");
    }
    let block_size = (*media).block_size as usize;
    if block_size == 0 {
        return Err("bad block size");
    }
    let disk_bytes = ((*media).last_block as usize + 1).saturating_mul(block_size);
    let bytes = if disk_bytes > MAX_BYTES {
        MAX_BYTES
    } else {
        disk_bytes
    };
    // ブロック単位で読む。
    let bytes = bytes / block_size * block_size;
    if bytes == 0 {
        return Err("volume is empty");
    }
    let buffer = alloc_bytes(boot_services, bytes)?;
    let status = ((*block).read_blocks)(
        block,
        (*media).media_id,
        0,
        bytes,
        buffer as *mut c_void,
    );
    if status.is_error() {
        return Err("ReadBlocks failed");
    }
    Ok(VolumeImage {
        data: buffer,
        bytes,
    })
}

unsafe fn boot_device(
    image_handle: efi::Handle,
    boot_services: *mut efi::BootServices,
) -> Result<efi::Handle, &'static str> {
    let mut loaded_image_ptr: *mut c_void = ptr::null_mut();
    let mut guid = loaded_image::PROTOCOL_GUID;
    let status =
        ((*boot_services).handle_protocol)(image_handle, &mut guid, &mut loaded_image_ptr);
    if status.is_error() || loaded_image_ptr.is_null() {
        return Err("LoadedImage for volume failed");
    }
    let loaded = loaded_image_ptr as *mut loaded_image::Protocol;
    Ok((*loaded).device_handle)
}

unsafe fn alloc_bytes(
    boot_services: *mut efi::BootServices,
    bytes: usize,
) -> Result<*mut u8, &'static str> {
    let mut buffer: *mut c_void = ptr::null_mut();
    let status = ((*boot_services).allocate_pool)(efi::LOADER_DATA, bytes, &mut buffer);
    if status.is_error() || buffer.is_null() {
        return Err("AllocatePool for volume failed");
    }
    Ok(buffer as *mut u8)
}

unsafe fn file_size(file_handle: *mut file::Protocol) -> Result<usize, &'static str> {
    let mut buffer = [0u8; 512];
    let mut buffer_size = buffer.len();
    let mut guid = file::INFO_ID;
    let status = ((*file_handle).get_info)(
        file_handle,
        &mut guid,
        &mut buffer_size,
        buffer.as_mut_ptr() as *mut c_void,
    );
    if status.is_error() {
        return Err("GetInfo failed");
    }
    let info = &*(buffer.as_ptr() as *const file::Info);
    Ok(info.file_size as usize)
}

fn utf16_fat_disk() -> [u16; 10] {
    // "\fat_disk"
    [
        b'\\' as u16,
        b'f' as u16,
        b'a' as u16,
        b't' as u16,
        b'_' as u16,
        b'd' as u16,
        b'i' as u16,
        b's' as u16,
        b'k' as u16,
        0,
    ]
}
