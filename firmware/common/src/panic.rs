//! Panic handler: `panic-probe` in debug, reset in release.
//!
//! In release a panic must not leave the board stuck: the reset goes through
//! the bootloader, where a new fw can be loaded.

#[cfg(debug_assertions)]
use panic_probe as _;

#[cfg(not(debug_assertions))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    cortex_m::peripheral::SCB::sys_reset()
}
