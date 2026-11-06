//! Mappa della flash. Gli offset sono relativi all'inizio della flash
//! (quelli richiesti da `embassy_rp::flash`); gli indirizzi XIP sono per la lettura.

pub const FLASH_SIZE: usize = 2 * 1024 * 1024;
pub const XIP_BASE: usize = 0x1000_0000;

pub const ERASE_SIZE: usize = 4096;
pub const PAGE_SIZE: usize = 256;

pub const BOOT_SIZE: usize = 512 * 1024;

pub const HEADER_OFFSET: usize = BOOT_SIZE;
pub const HEADER_SIZE: usize = ERASE_SIZE;

pub const APP_OFFSET: usize = HEADER_OFFSET + HEADER_SIZE;
pub const APP_MAX_SIZE: usize = FLASH_SIZE - APP_OFFSET;

pub const fn xip(offset: usize) -> usize {
    XIP_BASE + offset
}

/// Il fw applicativo, letto in XIP.
///
/// # Safety
/// `len` deve essere <= `APP_MAX_SIZE`; nessuna scrittura in flash in corso.
pub unsafe fn app_bytes(len: usize) -> &'static [u8] {
    unsafe { core::slice::from_raw_parts(xip(APP_OFFSET) as *const u8, len) }
}

pub fn header_bytes() -> &'static [u8] {
    // SAFETY: la partizione header è sempre mappata in XIP.
    unsafe { core::slice::from_raw_parts(xip(HEADER_OFFSET) as *const u8, crate::header::HEADER_LEN) }
}
