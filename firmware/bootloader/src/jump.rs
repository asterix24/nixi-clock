//! Jump to the application.

use cortex_m::peripheral::{NVIC, SCB};
use embassy_rp::pac;

use crate::partition;

/// Stops the peripherals used by the bootloader and jumps to the application.
pub fn jump_to_app() -> ! {
    cortex_m::interrupt::disable();

    // SAFETY: we are leaving the bootloader; no other code uses NVIC/RESETS.
    unsafe {
        (*NVIC::PTR).icer[0].write(u32::MAX);
        (*NVIC::PTR).icpr[0].write(u32::MAX);
    }
    pac::RESETS.reset().modify(|w| {
        w.set_pio0(true);
        w.set_dma(true);
        w.set_usbctrl(true);
    });

    let vt = partition::xip(partition::APP_OFFSET) as *const u32;
    // SAFETY: a valid header guarantees a vector table: [0]=SP, [1]=reset.
    unsafe {
        (*SCB::PTR).vtor.write(vt as u32);
        cortex_m::asm::bootstrap(vt.read() as *const u32, vt.add(1).read() as *const u32)
    }
}
