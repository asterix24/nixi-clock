//! Validation of the fw in flash against its header.

use md5::{Digest, Md5};
use nixi_common::header::Header;
use nixi_common::partition;

pub fn md5_of(data: &[u8]) -> [u8; 16] {
    let mut h = Md5::new();
    for chunk in data.chunks(1024) {
        h.update(chunk);
    }
    h.finalize().into()
}

/// Computes the md5 of the fw in flash and compares it with the header one.
pub fn verify_app(h: &Header) -> bool {
    // SAFETY: len already validated by `Header::parse`; no concurrent write.
    let app = unsafe { partition::app_bytes(h.len as usize) };
    md5_of(app) == h.md5
}

/// Header stored in flash, if valid (magic, length and md5 are correct).
pub fn read_valid() -> Option<Header> {
    let h = Header::parse(partition::header_bytes()).ok()?;
    verify_app(&h).then_some(h)
}
