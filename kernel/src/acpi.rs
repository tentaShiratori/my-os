//! ACPI の RSDP。ブートローダが UEFI の設定テーブルから渡してくれる。

use core::ptr;

/// 改訂2の RSDP は 36 バイト。
const RSDP_SIZE: usize = 36;

pub struct RsdpInfo {
    pub xsdt_address: u64,
}

/// 署名、改訂、チェックサムを確かめる。不正なら理由を返す。
pub fn read_rsdp(rsdp: *const u8) -> Result<RsdpInfo, &'static str> {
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
    Ok(RsdpInfo { xsdt_address: xsdt })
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
