#![no_std]
#![no_main]
#![allow(async_fn_in_trait)]

use core::str::from_utf8;

use embassy_executor::Spawner;
use embassy_net::StackResources;
use embassy_net::tcp::TcpSocket;
use embassy_rp::clocks::clk_sys_freq;
use embassy_rp::gpio::{Level, Output};
use embassy_rp::peripherals::{DMA_CH0, DMA_CH1, PIO0, SPI1, USB};
use embassy_rp::pio::InterruptHandler;
use embassy_rp::spi::{Blocking, Phase, Polarity, Spi};
use embassy_rp::{bind_interrupts, dma, usb};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embassy_time::Timer;
use embedded_io_async::Write;
use portable_atomic::{AtomicU16, Ordering};
use static_cell::StaticCell;

use heapless::String;
use log::{error, info};

use defmt::*;
// defmt Logging
use defmt_rtt as _;

use nixi_clock::{
    led_colors::Color,
    leds::LedManager,
    parser::{Command, reply},
};
use nixi_common::net::{self, WifiPeripherals};
use nixi_common::{logger, wifi};

type NetStack = embassy_net::Stack<'static>;
type NetControl = cyw43::Control<'static>;

const HELLO_MSG: &str = concat!(
    "\n== Hello, Nixi Clock v",
    env!("CARGO_PKG_VERSION"),
    " here! ==\n"
);

const N_LEDS_BACKLIGHT: usize = 24;
const DISPLAY_HZ: u64 = 25;
const DISPLAY_PERIOD_MS: u64 = 1000 / DISPLAY_HZ;

bind_interrupts!(struct Irqs {
    PIO0_IRQ_0 => InterruptHandler<PIO0>;
    DMA_IRQ_0 => dma::InterruptHandler<DMA_CH0>, dma::InterruptHandler<DMA_CH1>;
    USBCTRL_IRQ => usb::InterruptHandler<USB>;
});

static PROTO_PARSE: Channel<CriticalSectionRawMutex, String<128>, 2> = Channel::new();
static PROTO_RET: Channel<CriticalSectionRawMutex, String<64>, 2> = Channel::new();
static SIPO_MASK: AtomicU16 = AtomicU16::new(0);

#[embassy_executor::task]
async fn display_task(mut sipo: Spi<'static, SPI1, Blocking>, mut latch: Output<'static>) {
    loop {
        let mask = SIPO_MASK.load(Ordering::Relaxed);
        let mut buf = [(mask >> 8) as u8, mask as u8];
        if sipo.blocking_write(&mut buf).is_err() {
            error!("unable to write sipo");
        } else {
            Timer::after_micros(1).await;
            latch.set_level(Level::High);
            Timer::after_micros(1).await;
            latch.set_level(Level::Low);
        }
        Timer::after_millis(DISPLAY_PERIOD_MS).await;
    }
}

#[embassy_executor::task]
async fn clock_task() -> ! {
    let mut data: u16 = 0;
    loop {
        Timer::after_millis(1000).await;
        SIPO_MASK.store(data, Ordering::Relaxed);
        if data == 0 {
            data = 1;
        }
        data <<= 1;
    }
}

#[embassy_executor::task]
async fn connection_task(stack: NetStack, mut control: NetControl) -> ! {
    loop {
        if !stack.is_link_up() {
            // Join and DHCP, trying every credential in turn.
            while !wifi::connect_any(&mut control, stack).await {
                Timer::after_secs(2).await;
            }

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

#[embassy_executor::task]
async fn shell_task(stack: NetStack) -> ! {
    let mut rx_buffer = [0; 4096];
    let mut tx_buffer = [0; 4096];
    let mut tmp_buffer = [0; 4096];

    loop {
        let mut socket = TcpSocket::new(stack, &mut rx_buffer, &mut tx_buffer);
        socket.set_timeout(Some(embassy_time::Duration::from_secs(60)));
        if let Err(e) = socket.accept(20000).await {
            info!("accept error: {:?}", e);
            continue;
        }
        if let Err(e) = socket.write_all(HELLO_MSG.as_bytes()).await {
            info!("write error: {:?}", e);
        }
        loop {
            let n = match socket.read(&mut tmp_buffer).await {
                Ok(0) => {
                    info!("read EOF");
                    break;
                }
                Ok(n) => n,
                Err(e) => {
                    info!("read error: {:?}", e);
                    break;
                }
            };

            // Not utf8 or too long for the parser: refuse it, never panic.
            let line = from_utf8(&tmp_buffer[..n])
                .ok()
                .and_then(|s| String::<128>::try_from(s).ok());
            let Some(line) = line else {
                if socket.write_all(reply("Invalid input", false).as_bytes()).await.is_err() {
                    break;
                }
                continue;
            };
            info!("rxd {}", line.as_str());

            PROTO_PARSE.send(line).await;

            let ret_str = PROTO_RET.receive().await;
            if let Err(e) = socket.write_all(ret_str.as_bytes()).await {
                info!("write error: {:?}", e);
                break;
            }
        }
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = embassy_rp::init(Default::default());

    spawner.spawn(unwrap!(logger::logger_task(usb::Driver::new(p.USB, Irqs))));

    let mut led = Output::new(p.PIN_22, Level::Low);

    // Sipo and Piso constants
    //sipoEnable machine.Pin = machine.GPIO15
    //sipoLoad               = machine.GPIO17
    //sipoClk                = machine.GPIO18
    //sipoMosi               = machine.GPIO19
    //pisoMiso               = machine.GPIO16
    //pisoLoad               = machine.GPIO14
    let sipo_load = Output::new(p.PIN_8, Level::Low);
    let mut sipo_en = Output::new(p.PIN_9, Level::High);
    let mut sipo_clr = Output::new(p.PIN_7, Level::Low);
    let mut sipo_config = embassy_rp::spi::Config::default();
    sipo_config.frequency = 1_000_000;
    sipo_config.phase = Phase::CaptureOnFirstTransition;
    sipo_config.polarity = Polarity::IdleLow;
    let sipo = Spi::new_blocking_txonly(p.SPI1, p.PIN_10, p.PIN_11, sipo_config);
    sipo_clr.set_level(Level::High);
    sipo_en.set_level(Level::Low);

    let mut leds_backlight = {
        static mut BUF: [u16; LedManager::min_buffer_size(N_LEDS_BACKLIGHT + 1)] =
            [0u16; LedManager::min_buffer_size(N_LEDS_BACKLIGHT + 1)];

        // SAFETY: the buffer is scoped to this block and statically allocated above
        let buf = unsafe { core::ptr::addr_of_mut!(BUF).as_mut().unwrap() };
        LedManager::new(
            p.PWM_SLICE2,
            p.PIN_4,
            p.DMA_CH1,
            Irqs,
            N_LEDS_BACKLIGHT,
            buf,
        )
        .await
    };

    let mut hv_enable = Output::new(p.PIN_6, Level::Low);
    hv_enable.set_low();

    static RESOURCES: StaticCell<StackResources<3>> = StaticCell::new();
    let (stack, control) = net::start(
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
        cyw43::PowerManagementMode::PowerSave,
    )
    .await;

    spawner.spawn(unwrap!(connection_task(stack, control)));
    spawner.spawn(unwrap!(shell_task(stack)));
    spawner.spawn(unwrap!(display_task(sipo, sipo_load)));
    //spawner.spawn(unwrap!(clock_task()));

    info!("Starign app..");
    info!("{}", HELLO_MSG);

    let in_chan = PROTO_PARSE.dyn_receiver();
    let out_chan = PROTO_RET.dyn_sender();

    for i in 0..N_LEDS_BACKLIGHT {
        leds_backlight.set_led(i, Color::RED);
        leds_backlight.refresh().await;
        leds_backlight.all_off();
    }

    loop {
        let return_msg = match Command::try_from(in_chan.receive().await) {
            Ok(cmd) => match cmd {
                Command::Version => reply(env!("CARGO_PKG_VERSION"), true),
                Command::Out { mask } => {
                    SIPO_MASK.store(mask, Ordering::Relaxed);
                    reply("", true)
                }
                Command::Led { index, color } => {
                    leds_backlight.set_led(index, color);
                    leds_backlight.refresh().await;
                    reply("", true)
                }
                Command::Reset => {
                    out_chan.send(reply("", true)).await;
                    // Let the reply leave the board, then restart from the bootloader.
                    Timer::after_millis(500).await;
                    cortex_m::peripheral::SCB::sys_reset()
                }
                _ => reply("Invalid Command", false),
            },
            Err(e) => reply(e, false),
        };
        out_chan.send(return_msg).await;
        led.toggle();
    }
}
