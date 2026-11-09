#![no_std]
#![no_main]

mod header;
mod jump;
mod partition;
mod tftp;
mod updater;
mod wifi;

use cyw43::aligned_bytes;
use cyw43_pio::{DEFAULT_CLOCK_DIVIDER, PioSpi};

use embassy_executor::Spawner;
use embassy_net::StackResources;
use embassy_rp::clocks::RoscRng;
use embassy_rp::flash::Flash;
use embassy_rp::gpio::{Level, Output};
use embassy_rp::peripherals::{DMA_CH0, PIO0, USB};
use embassy_rp::pio::{InterruptHandler, Pio};
use embassy_rp::{bind_interrupts, dma, usb};
use embassy_time::{Duration, Timer, with_timeout};
use static_cell::StaticCell;

use defmt::unwrap;
use defmt_rtt as _;
use log::{info, warn};

use crate::tftp::{EVENTS, Event};
use crate::updater::Updater;

#[cfg(debug_assertions)]
use panic_probe as _;

/// In release a panic must not leave the board stuck: restart the bootloader.
#[cfg(not(debug_assertions))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    cortex_m::peripheral::SCB::sys_reset()
}

bind_interrupts!(struct Irqs {
    PIO0_IRQ_0 => InterruptHandler<PIO0>;
    DMA_IRQ_0 => dma::InterruptHandler<DMA_CH0>;
    USBCTRL_IRQ => usb::InterruptHandler<USB>;
});

/// Time left to a tftp client to stop the jump to a valid fw.
const BOOT_TIMEOUT: Duration = Duration::from_secs(2);
/// Pause between two passes over the credentials list.
const WIFI_RETRY: Duration = Duration::from_secs(2);
/// Lets the last tftp ACK leave the board before the jump.
const ACK_FLUSH: Duration = Duration::from_millis(200);

#[embassy_executor::task]
async fn logger_task(usb: embassy_rp::Peri<'static, USB>) {
    let driver = embassy_rp::usb::Driver::new(usb, Irqs);
    embassy_usb_logger::run!(1024, log::LevelFilter::Info, driver);
}

#[embassy_executor::task]
async fn cyw43_task(
    runner: cyw43::Runner<'static, cyw43::SpiBus<Output<'static>, PioSpi<'static, PIO0, 0>>>,
) -> ! {
    runner.run().await
}

#[embassy_executor::task]
async fn net_task(mut runner: embassy_net::Runner<'static, cyw43::NetDriver<'static>>) -> ! {
    runner.run().await
}

/// Waits for the start of a tftp transfer.
async fn transfer_started() {
    while !matches!(EVENTS.receive().await, Event::Started) {}
}

/// Waits for the end of the tftp transfer in progress.
async fn transfer_finished() -> bool {
    loop {
        if let Event::Finished(ok) = EVENTS.receive().await {
            return ok;
        }
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = embassy_rp::init(Default::default());

    spawner.spawn(unwrap!(logger_task(p.USB)));

    let mut rng = RoscRng;

    let fw = aligned_bytes!("../../cyw43/43439A0.bin");
    let clm = aligned_bytes!("../../cyw43/43439A0_clm.bin");
    let nvram = aligned_bytes!("../../cyw43/nvram_rp2040.bin");

    let pwr = Output::new(p.PIN_23, Level::Low);
    let cs = Output::new(p.PIN_25, Level::High);
    let mut pio = Pio::new(p.PIO0, Irqs);
    let spi = PioSpi::new(
        &mut pio.common,
        pio.sm0,
        DEFAULT_CLOCK_DIVIDER,
        pio.irq0,
        cs,
        p.PIN_24,
        p.PIN_29,
        dma::Channel::new(p.DMA_CH0, Irqs),
    );

    static STATE: StaticCell<cyw43::State> = StaticCell::new();
    let state = STATE.init(cyw43::State::new());
    let (net_device, mut control, runner) = cyw43::new(state, pwr, spi, fw, nvram).await;
    spawner.spawn(unwrap!(cyw43_task(runner)));

    control.init(clm).await;
    control.set_power_management(cyw43::PowerManagementMode::None).await;

    // Sockets: DHCP + tftp.
    static RESOURCES: StaticCell<StackResources<2>> = StaticCell::new();
    let (stack, runner) = embassy_net::new(
        net_device,
        embassy_net::Config::dhcpv4(Default::default()),
        RESOURCES.init(StackResources::new()),
        rng.next_u64(),
    );
    spawner.spawn(unwrap!(net_task(runner)));

    let mut updater = Some(Updater::new(Flash::new_blocking(p.FLASH)));
    let mut start_tftp = || {
        if let Some(u) = updater.take() {
            spawner.spawn(unwrap!(tftp::tftp_task(stack, u)));
        }
    };

    let mut connected = wifi::connect_any(&mut control, stack).await;
    if connected {
        start_tftp();
    }

    loop {
        let valid = header::read_valid().is_some();
        info!("boot: fw valid {}, wifi {}", valid, connected);

        match (valid, connected) {
            (true, false) => jump::jump_to_app(),
            (true, true) => {
                // A tftp request during the timeout cancels the jump.
                if with_timeout(BOOT_TIMEOUT, transfer_started()).await.is_err() {
                    jump::jump_to_app();
                }
            }
            (false, true) => {
                info!("boot: waiting for a fw via tftp");
                transfer_started().await;
            }
            (false, false) => {
                while !connected {
                    Timer::after(WIFI_RETRY).await;
                    connected = wifi::connect_any(&mut control, stack).await;
                }
                start_tftp();
                continue;
            }
        }

        if transfer_finished().await {
            info!("boot: update done");
            Timer::after(ACK_FLUSH).await;
            jump::jump_to_app();
        }
        // Failed transfer: the fw in flash is validated again. It is still
        // valid when the transfer was rejected before touching the flash.
        warn!("boot: update failed");
    }
}
