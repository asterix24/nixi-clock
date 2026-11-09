//! Start of the CYW43 WiFi chip and of the network stack.

use cyw43::{Control, PowerManagementMode, aligned_bytes};
use cyw43_pio::{DEFAULT_CLOCK_DIVIDER, PioSpi};
use embassy_executor::Spawner;
use embassy_net::{Stack, StackResources};
use embassy_rp::Peri;
use embassy_rp::clocks::RoscRng;
use embassy_rp::dma;
use embassy_rp::gpio::{Level, Output};
use embassy_rp::interrupt::typelevel::{Binding, DMA_IRQ_0, PIO0_IRQ_0};
use embassy_rp::peripherals::{DMA_CH0, PIN_23, PIN_24, PIN_25, PIN_29, PIO0};
use embassy_rp::pio::{InterruptHandler, Pio};
use static_cell::StaticCell;

/// Peripherals wired to the CYW43 on the Pico W.
pub struct WifiPeripherals {
    /// WL_ON, power enable
    pub pwr: Peri<'static, PIN_23>,
    pub cs: Peri<'static, PIN_25>,
    pub dio: Peri<'static, PIN_24>,
    pub clk: Peri<'static, PIN_29>,
    pub pio: Peri<'static, PIO0>,
    pub dma: Peri<'static, DMA_CH0>,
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

/// Powers on the WiFi chip and starts the network stack with DHCP.
///
/// The interrupt bindings and the socket storage belong to the caller: the
/// number of sockets and the power management differ between the bootloader
/// and the application. The network is not joined yet: see [`crate::wifi`].
pub async fn start<const SOCK: usize>(
    spawner: Spawner,
    p: WifiPeripherals,
    irqs: impl Binding<PIO0_IRQ_0, InterruptHandler<PIO0>>
    + Binding<DMA_IRQ_0, dma::InterruptHandler<DMA_CH0>>
    + Copy
    + 'static,
    resources: &'static mut StackResources<SOCK>,
    power: PowerManagementMode,
) -> (Stack<'static>, Control<'static>) {
    let fw = aligned_bytes!("../../cyw43/43439A0.bin");
    let clm = aligned_bytes!("../../cyw43/43439A0_clm.bin");
    let nvram = aligned_bytes!("../../cyw43/nvram_rp2040.bin");

    let pwr = Output::new(p.pwr, Level::Low);
    let cs = Output::new(p.cs, Level::High);
    let mut pio = Pio::new(p.pio, irqs);
    let spi = PioSpi::new(
        &mut pio.common,
        pio.sm0,
        DEFAULT_CLOCK_DIVIDER,
        pio.irq0,
        cs,
        p.dio,
        p.clk,
        dma::Channel::new(p.dma, irqs),
    );

    static STATE: StaticCell<cyw43::State> = StaticCell::new();
    let state = STATE.init(cyw43::State::new());
    let (net_device, mut control, runner) = cyw43::new(state, pwr, spi, fw, nvram).await;
    spawner.spawn(defmt::unwrap!(cyw43_task(runner)));

    control.init(clm).await;
    control.set_power_management(power).await;

    let (stack, runner) = embassy_net::new(
        net_device,
        embassy_net::Config::dhcpv4(Default::default()),
        resources,
        RoscRng.next_u64(),
    );
    spawner.spawn(defmt::unwrap!(net_task(runner)));

    (stack, control)
}
