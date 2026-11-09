#![no_std]
#![no_main]
#![allow(async_fn_in_trait)]

use cyw43::{JoinOptions, aligned_bytes};
use cyw43_pio::{DEFAULT_CLOCK_DIVIDER, PioSpi};

use embassy_executor::Spawner;
use embassy_net::StackResources;
use embassy_rp::clocks::RoscRng;
use embassy_rp::clocks::clk_sys_freq;
use embassy_rp::gpio::{Level, Output};
use embassy_rp::peripherals::{DMA_CH0, PIO0, USB};
use embassy_rp::pio::{InterruptHandler, Pio};
use embassy_rp::{bind_interrupts, dma, usb};
use static_cell::StaticCell;

use defmt::*;
use log::info;
use {defmt_rtt as _, panic_probe as _};

type NetStack = embassy_net::Stack<'static>;
type NetControl = cyw43::Control<'static>;

bind_interrupts!(struct Irqs {
    PIO0_IRQ_0 => InterruptHandler<PIO0>;
    DMA_IRQ_0 => dma::InterruptHandler<DMA_CH0>;
    USBCTRL_IRQ => usb::InterruptHandler<USB>;
});

const WIFI_NETWORK: &str = env!("SSID");
const WIFI_PASSWORD: &str = env!("PASSWORD");
const WIFI_NETWORK_FOLDBACK: &str = env!("SSID_FOLDBACK");
const WIFI_PASSWORD_FOLDBACK: &str = env!("PASSWORD_FOLDBACK");

#[embassy_executor::task]
async fn logger_task(usb: embassy_rp::Peri<'static, embassy_rp::peripherals::USB>) {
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

#[embassy_executor::task]
async fn connection_task(stack: &'static NetStack, mut control: NetControl) -> ! {
    loop {
        if !stack.is_link_up() {
            let mut ssid = WIFI_NETWORK;
            let mut pass = WIFI_PASSWORD;
            let mut flag = true;
            while let Err(err) = control.join(ssid, JoinOptions::new(pass.as_bytes())).await {
                info!("join failed: {:?}", err);
                if flag {
                    ssid = WIFI_NETWORK_FOLDBACK;
                    pass = WIFI_PASSWORD_FOLDBACK;
                } else {
                    ssid = WIFI_NETWORK;
                    pass = WIFI_PASSWORD;
                }
                flag = !flag;
            }
            info!("waiting for link...");
            stack.wait_link_up().await;

            info!("waiting for DHCP...");
            stack.wait_config_up().await;

            // And now we can use it!
            info!("Stack is up!");
            if let Some(config) = stack.config_v4() {
                info!("IP: {}", config.address);
            }
            control.gpio_set(1, true).await;
        }
        embassy_time::Timer::after_secs(5).await;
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

    let mut led = Output::new(p.PIN_22, Level::Low);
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
    control
        .set_power_management(cyw43::PowerManagementMode::PowerSave)
        .await;

    let config = embassy_net::Config::dhcpv4(Default::default());

    // Init network stack
    static RESOURCES: StaticCell<StackResources<3>> = StaticCell::new();
    static STACK: StaticCell<NetStack> = StaticCell::new();
    let (stack, runner) = embassy_net::new(
        net_device,
        config,
        RESOURCES.init(StackResources::new()),
        rng.next_u64(),
    );

    let stack = STACK.init(stack);

    spawner.spawn(unwrap!(net_task(runner)));
    spawner.spawn(unwrap!(connection_task(stack, control)));

    info!("clk {}", clk_sys_freq());

    loop {
        embassy_time::Timer::after_millis(250).await;
        led.toggle();
    }
}
