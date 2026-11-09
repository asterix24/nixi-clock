//! Jump to the application.

use cortex_m::peripheral::{NVIC, SCB};
use embassy_rp::pac;

use nixi_common::partition;

/// GPIO driving WL_ON, the power enable of the CYW43.
const WL_ON_PIN: usize = 23;

/// Stops the peripherals used by the bootloader and jumps to the application.
pub fn jump_to_app() -> ! {
    cortex_m::interrupt::disable();

    // SAFETY: we are leaving the bootloader; no other code uses NVIC/RESETS.
    unsafe {
        (*NVIC::PTR).icer[0].write(u32::MAX);
        (*NVIC::PTR).icpr[0].write(u32::MAX);
    }
    // Power off the WiFi chip: the application starts it from scratch.
    pac::SIO.gpio_out(0).value_clr().write_value(1 << WL_ON_PIN);
    // The application resets every other peripheral in its own init, USB
    // excluded; the ones that could still be running are stopped here.
    pac::RESETS.reset().modify(|w| {
        w.set_pio0(true);
        w.set_dma(true);
        w.set_usbctrl(true);
        w.set_timer(true);
    });

    let vt = partition::xip(partition::APP_OFFSET) as *const u32;
    // SAFETY: a valid header guarantees a vector table: [0]=SP, [1]=reset.
    // Every interrupt source is masked in the NVIC, so interrupts can be
    // enabled again: the application expects them enabled, as after a reset.
    unsafe {
        (*SCB::PTR).vtor.write(vt as u32);
        cortex_m::interrupt::enable();
        cortex_m::asm::bootstrap(vt.read() as *const u32, vt.add(1).read() as *const u32)
    }
}
