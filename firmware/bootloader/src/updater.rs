//! Writes the fw to flash from the tftp stream (header + fw).

use embassy_rp::flash::{Blocking, Flash};
use embassy_rp::peripherals::FLASH;

use nixi_common::header::{HEADER_LEN, Header, HeaderError};
use nixi_common::partition::*;

use crate::verify::md5_of;

pub type BootFlash = Flash<'static, FLASH, Blocking, FLASH_SIZE>;

#[derive(defmt::Format)]
pub enum UpdateError {
    Header(HeaderError),
    Flash,
    Length,
    Md5,
}

pub struct Updater {
    flash: BootFlash,
    header: Option<Header>,
    page: [u8; PAGE_SIZE],
    page_fill: usize,
    /// fw bytes already written to flash (complete pages)
    written: usize,
    /// fw bytes received
    received: usize,
}

impl Updater {
    pub fn new(flash: BootFlash) -> Self {
        Self { flash, header: None, page: [0xFF; PAGE_SIZE], page_fill: 0, written: 0, received: 0 }
    }

    /// Start of a transfer: any previous state is discarded.
    pub fn reset(&mut self) {
        self.header = None;
        self.page = [0xFF; PAGE_SIZE];
        self.page_fill = 0;
        self.written = 0;
        self.received = 0;
    }

    /// File data, in order. The first call must contain the header.
    pub fn push(&mut self, mut data: &[u8]) -> Result<(), UpdateError> {
        if self.header.is_none() {
            let h = Header::parse(data).map_err(UpdateError::Header)?;
            // Invalidate the current fw before touching the application.
            self.flash
                .blocking_erase(HEADER_OFFSET as u32, (HEADER_OFFSET + HEADER_SIZE) as u32)
                .map_err(|_| UpdateError::Flash)?;
            self.header = Some(h);
            data = &data[HEADER_LEN..];
        }
        let total = self.header.unwrap().len as usize;
        if self.received + data.len() > total {
            return Err(UpdateError::Length);
        }
        self.received += data.len();
        while !data.is_empty() {
            let n = (PAGE_SIZE - self.page_fill).min(data.len());
            self.page[self.page_fill..self.page_fill + n].copy_from_slice(&data[..n]);
            self.page_fill += n;
            data = &data[n..];
            if self.page_fill == PAGE_SIZE {
                self.flush_page()?;
            }
        }
        Ok(())
    }

    fn flush_page(&mut self) -> Result<(), UpdateError> {
        let off = APP_OFFSET + self.written;
        if self.written % ERASE_SIZE == 0 {
            self.flash
                .blocking_erase(off as u32, (off + ERASE_SIZE) as u32)
                .map_err(|_| UpdateError::Flash)?;
        }
        self.flash.blocking_write(off as u32, &self.page).map_err(|_| UpdateError::Flash)?;
        self.written += PAGE_SIZE;
        self.page = [0xFF; PAGE_SIZE];
        self.page_fill = 0;
        Ok(())
    }

    /// End of file: write the last page, verify the md5 and write the header.
    pub fn finish(&mut self) -> Result<(), UpdateError> {
        let h = self.header.ok_or(UpdateError::Length)?;
        if self.received != h.len as usize {
            return Err(UpdateError::Length);
        }
        if self.page_fill > 0 {
            self.flush_page()?;
        }
        // SAFETY: len validated by Header::parse; writing is finished.
        let app = unsafe { app_bytes(h.len as usize) };
        if md5_of(app) != h.md5 {
            return Err(UpdateError::Md5);
        }
        // The header is written last: it is what makes the fw valid.
        let mut page = [0xFFu8; PAGE_SIZE];
        page[..HEADER_LEN].copy_from_slice(&h.to_bytes());
        self.flash.blocking_write(HEADER_OFFSET as u32, &page).map_err(|_| UpdateError::Flash)?;
        self.header = None;
        Ok(())
    }
}
