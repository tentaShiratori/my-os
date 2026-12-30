//! ACPI の表。ブートローダが渡した RSDP から、XSDT と FADT を辿る。

use core::arch::asm;
use core::ptr;

const RSDP_SIZE: usize = 36;
const HEADER_SIZE: usize = 36;

pub struct AcpiInfo {
    pub xsdt_address: u64,
    pub fadt_address: u64,
    /// PM タイマの I/O ポート。
    pub pm_tmr_blk: u32,
    /// 1 なら PM タイマは 32 ビット。0 なら 24 ビット。
    pub pm_timer_32bit: bool,
}

static mut INFO: Option<AcpiInfo> = None;

pub fn info() -> Option<&'static AcpiInfo> {
    unsafe { (*core::ptr::addr_of!(INFO)).as_ref() }
}

/// RSDP を確かめ、XSDT から FADT を探す。
pub fn init(rsdp: *const u8) -> Result<(), &'static str> {
    let xsdt_address = read_rsdp(rsdp)?;
    let fadt_address = find_fadt(xsdt_address)?;
    let (pm_tmr_blk, pm_timer_32bit) = read_fadt(fadt_address)?;
    unsafe {
        INFO = Some(AcpiInfo {
            xsdt_address,
            fadt_address,
            pm_tmr_blk,
            pm_timer_32bit,
        });
    }
    Ok(())
}

fn read_rsdp(rsdp: *const u8) -> Result<u64, &'static str> {
    if rsdp.is_null() {
        return Err("RSDP is null");
    }
    let mut bytes = [0u8; RSDP_SIZE];
    unsafe {
        ptr::copy_nonoverlapping(rsdp, bytes.as_mut_ptr(), RSDP_SIZE);
    }
    if &bytes[0..8] != b"RSD PTR " {
        return Err("RSDP signature is wrong");
    }
    if bytes[15] != 2 {
        return Err("RSDP revision is not 2");
    }
    if checksum(&bytes[..20]) != 0 {
        return Err("RSDP checksum of first 20 bytes is wrong");
    }
    if checksum(&bytes) != 0 {
        return Err("RSDP checksum of 36 bytes is wrong");
    }
    let xsdt = u64::from_le_bytes(bytes[24..32].try_into().unwrap());
    if xsdt == 0 {
        return Err("XSDT address is zero");
    }
    Ok(xsdt)
}

fn find_fadt(xsdt_address: u64) -> Result<u64, &'static str> {
    let header = read_header(xsdt_address)?;
    if &header.signature != b"XSDT" {
        return Err("XSDT signature is wrong");
    }
    if header.length < HEADER_SIZE as u32 {
        return Err("XSDT length is too small");
    }
    let entries = ((header.length as usize) - HEADER_SIZE) / 8;
    let mut i = 0;
    while i < entries {
        let addr = read_u64(xsdt_address + HEADER_SIZE as u64 + (i as u64) * 8);
        let table = read_header(addr)?;
        if &table.signature == b"FACP" {
            return Ok(addr);
        }
        i += 1;
    }
    Err("FADT not found")
}

fn read_fadt(fadt_address: u64) -> Result<(u32, bool), &'static str> {
    let header = read_header(fadt_address)?;
    if &header.signature != b"FACP" {
        return Err("FADT signature is wrong");
    }
    // 本と同じく、使う欄はオフセット 76 と 112。表は 276 バイトある。
    if header.length < 116 {
        return Err("FADT is too short");
    }
    let pm_tmr_blk = read_u32(fadt_address + 76);
    let flags = read_u32(fadt_address + 112);
    if pm_tmr_blk == 0 {
        return Err("PM timer port is zero");
    }
    Ok((pm_tmr_blk, flags & (1 << 8) != 0))
}

struct Header {
    signature: [u8; 4],
    length: u32,
}

fn read_header(addr: u64) -> Result<Header, &'static str> {
    if addr == 0 {
        return Err("ACPI table address is zero");
    }
    let mut signature = [0u8; 4];
    unsafe {
        ptr::copy_nonoverlapping(addr as *const u8, signature.as_mut_ptr(), 4);
    }
    Ok(Header {
        signature,
        length: read_u32(addr + 4),
    })
}

fn read_u32(addr: u64) -> u32 {
    unsafe { ptr::read_unaligned(addr as *const u32) }
}

fn read_u64(addr: u64) -> u64 {
    unsafe { ptr::read_unaligned(addr as *const u64) }
}

fn checksum(bytes: &[u8]) -> u8 {
    let mut sum = 0u8;
    let mut i = 0;
    while i < bytes.len() {
        sum = sum.wrapping_add(bytes[i]);
        i += 1;
    }
    sum
}

/// PM タイマのいまの値。周波数は 3579545 Hz。
pub fn pm_timer_count() -> u32 {
    let Some(info) = info() else {
        return 0;
    };
    let mut value = unsafe { inl(info.pm_tmr_blk as u16) };
    if !info.pm_timer_32bit {
        value &= 0x00ff_ffff;
    }
    value
}

/// PM タイマを繰り返し読んで、指定ミリ秒だけ待つ。
pub fn wait_millis(millis: u32) {
    let Some(info) = info() else {
        return;
    };
    let start = pm_timer_count();
    let wait = 3_579_545u32.saturating_mul(millis) / 1000;
    let mask = if info.pm_timer_32bit {
        0xffff_ffff
    } else {
        0x00ff_ffff
    };
    loop {
        let now = pm_timer_count();
        let elapsed = if now >= start {
            now - start
        } else {
            (mask - start) + now + 1
        };
        if elapsed >= wait {
            break;
        }
    }
}

unsafe fn inl(port: u16) -> u32 {
    let value: u32;
    asm!("in eax, dx", in("dx") port, out("eax") value, options(nomem, nostack, preserves_flags));
    value
}
