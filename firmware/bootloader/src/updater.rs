//! Scrittura del fw in flash a partire dallo stream tftp (header + fw).

use embassy_rp::flash::{Blocking, Flash};
use embassy_rp::peripherals::FLASH;

use crate::header::{Header, HEADER_LEN, HeaderError, md5_of};
use crate::partition::*;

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
    /// byte di fw già scritti in flash (pagine complete)
    written: usize,
    /// byte di fw ricevuti
    received: usize,
}

impl Updater {
    pub fn new(flash: BootFlash) -> Self {
        Self { flash, header: None, page: [0xFF; PAGE_SIZE], page_fill: 0, written: 0, received: 0 }
    }

    /// Inizio trasferimento: tutto lo stato precedente è scartato.
    pub fn reset(&mut self) {
        self.header = None;
        self.page_fill = 0;
        self.written = 0;
        self.received = 0;
    }

    /// Dati in ordine del file. La prima chiamata deve contenere l'header.
    pub fn push(&mut self, mut data: &[u8]) -> Result<(), UpdateError> {
        if self.header.is_none() {
            let h = Header::parse(data).map_err(UpdateError::Header)?;
            // Invalida il fw corrente prima di toccare l'applicativo.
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

    /// Fine file: scrive l'ultima pagina, verifica l'md5 e scrive l'header.
    pub fn finish(&mut self) -> Result<(), UpdateError> {
        let h = self.header.ok_or(UpdateError::Length)?;
        if self.received != h.len as usize {
            return Err(UpdateError::Length);
        }
        if self.page_fill > 0 {
            self.flush_page()?;
        }
        // SAFETY: len validata da Header::parse; scrittura terminata.
        let app = unsafe { app_bytes(h.len as usize) };
        if md5_of(app) != h.md5 {
            return Err(UpdateError::Md5);
        }
        // L'header è scritto per ultimo: è ciò che rende valido il fw.
        let mut page = [0xFFu8; PAGE_SIZE];
        page[..HEADER_LEN].copy_from_slice(&h.to_bytes());
        self.flash.blocking_write(HEADER_OFFSET as u32, &page).map_err(|_| UpdateError::Flash)?;
        self.header = None;
        Ok(())
    }
}
