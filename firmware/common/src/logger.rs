//! Logger on the USB serial port, backend of the `log` crate.

use embassy_rp::peripherals::USB;
use embassy_rp::usb::Driver;

/// The driver is built by the caller, which owns the interrupt bindings.
#[embassy_executor::task]
pub async fn logger_task(driver: Driver<'static, USB>) {
    embassy_usb_logger::run!(1024, log::LevelFilter::Info, driver);
}
