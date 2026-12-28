//! PCI デバイスの探索。設定空間は I/O ポート 0xCF8 / 0xCFC で読む。

use core::arch::asm;

const CONFIG_ADDRESS: u16 = 0x0cf8;
const CONFIG_DATA: u16 = 0x0cfc;
const MAX_DEVICES: usize = 32;

#[derive(Clone, Copy)]
pub struct PciDevice {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub vendor_id: u16,
    pub class_code: u32,
}

static mut DEVICES: [PciDevice; MAX_DEVICES] = [PciDevice {
    bus: 0,
    device: 0,
    function: 0,
    vendor_id: 0,
    class_code: 0,
}; MAX_DEVICES];
static mut DEVICE_COUNT: usize = 0;

pub fn devices() -> &'static [PciDevice] {
    unsafe { &DEVICES[..DEVICE_COUNT] }
}

pub fn scan_all() {
    unsafe {
        DEVICE_COUNT = 0;
    }
    scan_bus(0);
}

fn scan_bus(bus: u8) {
    let mut device = 0u8;
    while device < 32 {
        scan_device(bus, device);
        device += 1;
    }
}

fn scan_device(bus: u8, device: u8) {
    let vendor = read_vendor(bus, device, 0);
    if vendor == 0xffff {
        return;
    }

    scan_function(bus, device, 0);

    // ヘッダタイプのビット7が立っていれば、マルチファンクションデバイス。
    let header = read_header_type(bus, device, 0);
    if header & 0x80 != 0 {
        let mut function = 1u8;
        while function < 8 {
            if read_vendor(bus, device, function) != 0xffff {
                scan_function(bus, device, function);
            }
            function += 1;
        }
    }
}

fn scan_function(bus: u8, device: u8, function: u8) {
    let vendor_id = read_vendor(bus, device, function);
    if vendor_id == 0xffff {
        return;
    }

    let class_reg = read_config(bus, device, function, 0x08);
    let class_code = class_reg >> 8;
    add_device(PciDevice {
        bus,
        device,
        function,
        vendor_id,
        class_code,
    });

    // PCI-PCI ブリッジなら、セカンダリバスへ降りる。
    let class = ((class_code >> 16) & 0xff) as u8;
    let subclass = ((class_code >> 8) & 0xff) as u8;
    if class == 0x06 && subclass == 0x04 {
        let buses = read_config(bus, device, function, 0x18);
        let secondary = ((buses >> 8) & 0xff) as u8;
        if secondary != 0 && secondary != bus {
            scan_bus(secondary);
        }
    }
}

fn add_device(device: PciDevice) {
    unsafe {
        if DEVICE_COUNT < MAX_DEVICES {
            DEVICES[DEVICE_COUNT] = device;
            DEVICE_COUNT += 1;
        }
    }
}

pub fn is_xhci(device: &PciDevice) -> bool {
    device.class_code == 0x0c0330
}

/// Intel 製の xHCI を優先して探す。
pub fn find_xhci() -> Option<PciDevice> {
    let mut fallback = None;
    for device in devices() {
        if !is_xhci(device) {
            continue;
        }
        if device.vendor_id == 0x8086 {
            return Some(*device);
        }
        if fallback.is_none() {
            fallback = Some(*device);
        }
    }
    fallback
}

pub fn read_bar0(device: &PciDevice) -> u64 {
    let bar0 = read_config(device.bus, device.device, device.function, 0x10);
    let mut addr = (bar0 & !0x0f) as u64;
    // 64ビット BAR なら、次のレジスタが上位32ビット。
    if bar0 & 0x06 == 0x04 {
        let bar1 = read_config(device.bus, device.device, device.function, 0x14);
        addr |= (bar1 as u64) << 32;
    }
    addr
}

pub fn enable_bus_master(device: &PciDevice) {
    let mut command = read_config(device.bus, device.device, device.function, 0x04);
    command |= 0x0006; // Memory Space | Bus Master
    write_config(device.bus, device.device, device.function, 0x04, command);
}

/// Intel 機では、EHCI 側に残っているポートを xHCI へ切り替えることがある。
pub fn switch_intel_ehci_to_xhci(device: &PciDevice) {
    if device.vendor_id != 0x8086 {
        return;
    }
    let ports = read_config(device.bus, device.device, device.function, 0xd0);
    write_config(device.bus, device.device, device.function, 0xd8, ports);
    write_config(device.bus, device.device, device.function, 0xd0, ports);
}

fn read_vendor(bus: u8, device: u8, function: u8) -> u16 {
    (read_config(bus, device, function, 0x00) & 0xffff) as u16
}

fn read_header_type(bus: u8, device: u8, function: u8) -> u8 {
    ((read_config(bus, device, function, 0x0c) >> 16) & 0xff) as u8
}

pub fn read_config(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    let address = 0x8000_0000u32
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | ((offset as u32) & 0xfc);
    unsafe {
        outl(CONFIG_ADDRESS, address);
        inl(CONFIG_DATA)
    }
}

fn write_config(bus: u8, device: u8, function: u8, offset: u8, value: u32) {
    let address = 0x8000_0000u32
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | ((offset as u32) & 0xfc);
    unsafe {
        outl(CONFIG_ADDRESS, address);
        outl(CONFIG_DATA, value);
    }
}

unsafe fn outl(port: u16, value: u32) {
    asm!("out dx, eax", in("dx") port, in("eax") value, options(nomem, nostack, preserves_flags));
}

unsafe fn inl(port: u16) -> u32 {
    let value: u32;
    asm!("in eax, dx", in("dx") port, out("eax") value, options(nomem, nostack, preserves_flags));
    value
}
