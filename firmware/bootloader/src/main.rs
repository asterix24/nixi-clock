#![no_std]
#![no_main]

mod jump;
mod tftp;
mod updater;
mod verify;

use embassy_executor::Spawner;
use embassy_net::StackResources;
use embassy_rp::flash::Flash;
use embassy_rp::peripherals::{DMA_CH0, PIO0, USB};
use embassy_rp::pio::InterruptHandler;
use embassy_rp::{bind_interrupts, dma, usb};
use embassy_time::{Duration, Timer, with_timeout};
use static_cell::StaticCell;

use defmt::unwrap;
use defmt_rtt as _;
use log::{info, warn};

use nixi_common::net::{self, WifiPeripherals};
use nixi_common::{logger, wifi};

use crate::tftp::{EVENTS, Event};
use crate::updater::Updater;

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

    spawner.spawn(unwrap!(logger::logger_task(usb::Driver::new(p.USB, Irqs))));

    // Sockets: DHCP + tftp.
    static RESOURCES: StaticCell<StackResources<2>> = StaticCell::new();
    let (stack, mut control) = net::start(
        spawner,
        WifiPeripherals {
            pwr: p.PIN_23,
            cs: p.PIN_25,
            dio: p.PIN_24,
            clk: p.PIN_29,
            pio: p.PIO0,
            dma: p.DMA_CH0,
        },
        Irqs,
        RESOURCES.init(StackResources::new()),
        cyw43::PowerManagementMode::None,
    )
    .await;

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
        let valid = verify::read_valid().is_some();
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
