//! Application header: magic (4) | md5 (16) | fw length (4), little-endian.

use crate::partition;

pub const HEADER_LEN: usize = 24;
/// "NIXI", little-endian.
pub const MAGIC: u32 = 0x4958_494E;

#[derive(Clone, Copy, PartialEq, Eq, defmt::Format)]
pub struct Header {
    pub md5: [u8; 16],
    pub len: u32,
}

#[derive(Clone, Copy, defmt::Format)]
pub enum HeaderError {
    TooShort,
    BadMagic,
    BadLength,
}

impl Header {
    pub fn parse(buf: &[u8]) -> Result<Self, HeaderError> {
        if buf.len() < HEADER_LEN {
            return Err(HeaderError::TooShort);
        }
        if u32::from_le_bytes(buf[0..4].try_into().unwrap()) != MAGIC {
            return Err(HeaderError::BadMagic);
        }
        let len = u32::from_le_bytes(buf[20..24].try_into().unwrap());
        if len == 0 || len as usize > partition::APP_MAX_SIZE {
            return Err(HeaderError::BadLength);
        }
        Ok(Self { md5: buf[4..20].try_into().unwrap(), len })
    }

    pub fn to_bytes(&self) -> [u8; HEADER_LEN] {
        let mut out = [0u8; HEADER_LEN];
        out[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        out[4..20].copy_from_slice(&self.md5);
        out[20..24].copy_from_slice(&self.len.to_le_bytes());
        out
    }
}
