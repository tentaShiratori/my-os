//! 起動ディスクからファイルを読む。

use core::ffi::c_void;
use core::ptr;
use r_efi::efi;
use r_efi::protocols::file;
use r_efi::protocols::loaded_image;
use r_efi::protocols::simple_file_system;

/// このアプリが載っているディスクのルートディレクトリを開く。
///
/// # Safety
///
/// `image_handle` と `boot_services` は UEFI から渡された有効な値であること。
pub unsafe fn open_root_dir(
    image_handle: efi::Handle,
    boot_services: *mut efi::BootServices,
) -> Result<*mut file::Protocol, &'static str> {
    let mut loaded_image_ptr: *mut c_void = ptr::null_mut();
    let mut guid = loaded_image::PROTOCOL_GUID;
    let status =
        ((*boot_services).handle_protocol)(image_handle, &mut guid, &mut loaded_image_ptr);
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

/// ルートディレクトリからファイル全体を読み、AllocatePool したバッファを返す。
///
/// # Safety
///
/// `root` と `boot_services` が有効であること。
pub unsafe fn read_file(
    root: *mut file::Protocol,
    boot_services: *mut efi::BootServices,
    name: &mut [u16],
) -> Result<(*mut u8, usize), &'static str> {
    let mut file_handle: *mut file::Protocol = ptr::null_mut();
    let status = ((*root).open)(
        root,
        &mut file_handle,
        name.as_mut_ptr(),
        file::MODE_READ,
        0,
    );
    if status.is_error() || file_handle.is_null() {
        return Err("Open kernel.elf failed");
    }

    let file_size = file_size(file_handle)?;
    if file_size == 0 {
        ((*file_handle).close)(file_handle);
        return Err("kernel.elf is empty");
    }

    let mut buffer: *mut c_void = ptr::null_mut();
    let status = ((*boot_services).allocate_pool)(efi::LOADER_DATA, file_size, &mut buffer);
    if status.is_error() || buffer.is_null() {
        ((*file_handle).close)(file_handle);
        return Err("AllocatePool for kernel failed");
    }

    let mut read_size = file_size;
    let status = ((*file_handle).read)(file_handle, &mut read_size, buffer);
    ((*file_handle).close)(file_handle);
    if status.is_error() || read_size != file_size {
        ((*boot_services).free_pool)(buffer);
        return Err("Read kernel.elf failed");
    }

    Ok((buffer as *mut u8, file_size))
}

unsafe fn file_size(file_handle: *mut file::Protocol) -> Result<usize, &'static str> {
    // ファイル名まで含むので、余裕のあるバッファを使う。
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

pub fn utf16_kernel_name() -> [u16; 12] {
    // "\kernel.elf"
    [
        b'\\' as u16,
        b'k' as u16,
        b'e' as u16,
        b'r' as u16,
        b'n' as u16,
        b'e' as u16,
        b'l' as u16,
        b'.' as u16,
        b'e' as u16,
        b'l' as u16,
        b'f' as u16,
        0,
    ]
}
