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
use log::{info, warn};
use static_cell::StaticCell;
use {defmt_rtt as _, panic_probe as _};

use tftp::{EVENTS, Event};

type NetStack = embassy_net::Stack<'static>;

/// Attesa prima del salto, dopo WiFi e verifica del fw.
const BOOT_TIMEOUT: Duration = Duration::from_secs(2);
const RETRY_PERIOD: Duration = Duration::from_secs(2);
const DHCP_TIMEOUT: Duration = Duration::from_secs(10);

bind_interrupts!(struct Irqs {
    PIO0_IRQ_0 => InterruptHandler<PIO0>;
    DMA_IRQ_0 => dma::InterruptHandler<DMA_CH0>;
    USBCTRL_IRQ => usb::InterruptHandler<USB>;
});

#[embassy_executor::task]
async fn logger_task(usb: embassy_rp::Peri<'static, USB>) {
    let driver = usb::Driver::new(usb, Irqs);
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

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = embassy_rp::init(Default::default());
    spawner.spawn(logger_task(p.USB).unwrap());
    info!("nixi-clock bootloader v{}", env!("CARGO_PKG_VERSION"));

    let fw = aligned_bytes!("../../firmware/43439A0.bin");
    let clm = aligned_bytes!("../../firmware/43439A0_clm.bin");
    let nvram = aligned_bytes!("../../firmware/nvram_rp2040.bin");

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
    spawner.spawn(cyw43_task(runner).unwrap());
    control.init(clm).await;

    static RESOURCES: StaticCell<StackResources<3>> = StaticCell::new();
    static STACK: StaticCell<NetStack> = StaticCell::new();
    let (stack, runner) = embassy_net::new(
        net_device,
        embassy_net::Config::dhcpv4(Default::default()),
        RESOURCES.init(StackResources::new()),
        RoscRng.next_u64(),
    );
    let stack = &*STACK.init(stack);
    spawner.spawn(net_task(runner).unwrap());

    let flash = Flash::new_blocking(p.FLASH);
    let mut flash = Some(flash);

    // 1. WiFi (un giro sulla lista di credenziali) e, se connesso, server tftp.
    let mut tftp_up = false;
    if wifi_up(&mut control, stack).await {
        spawner
            .spawn(tftp::tftp_task(*stack, updater::Updater::new(flash.take().unwrap())).unwrap());
        tftp_up = true;
    }

    // 2. Validazione del fw (header + md5).
    let mut valid = header::read_valid().is_some();
    info!("fw {}", if valid { "valid" } else { "invalid" });

    // 3. Fw valido: salta subito se manca la rete, altrimenti dopo il timeout.
    if valid && !tftp_up {
        jump::jump_to_app();
    }

    // 4. Fw non valido e WiFi assente: riprova finché non si connette.
    while !tftp_up {
        Timer::after(RETRY_PERIOD).await;
        if wifi_up(&mut control, stack).await {
            spawner.spawn(
                tftp::tftp_task(*stack, updater::Updater::new(flash.take().unwrap())).unwrap(),
            );
            tftp_up = true;
        }
    }

    // 5. Attesa eventi tftp; con fw valido, scaduto il timeout si salta.
    loop {
        let ev = if valid {
            match with_timeout(BOOT_TIMEOUT, EVENTS.receive()).await {
                Ok(ev) => ev,
                Err(_) => jump::jump_to_app(),
            }
        } else {
            EVENTS.receive().await
        };
        match ev {
            Event::Started => valid = false, // annulla il salto: il fw sta per cambiare
            Event::Finished(true) => jump::jump_to_app(),
            Event::Finished(false) => {
                warn!("Update fail");
                valid = false;
            }
        }
    }
}

/// Un tentativo di connessione + attesa dell'indirizzo DHCP.
async fn wifi_up(control: &mut cyw43::Control<'static>, stack: &NetStack) -> bool {
    if !wifi::connect_any(control).await {
        return false;
    }
    match with_timeout(DHCP_TIMEOUT, stack.wait_config_up()).await {
        Ok(()) => {
            info!("Network up: {:?}", stack.config_v4().map(|c| c.address));
            true
        }
        Err(_) => {
            warn!("dhcp in timeout");
            control.leave().await;
            false
        }
    }
}
