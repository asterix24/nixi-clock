use crate::led_colors::Color;
use embassy_rp::Peri;
use embassy_rp::clocks::clk_sys_freq;
use embassy_rp::dma::{Channel, ChannelInstance};
use embassy_rp::interrupt::typelevel::Binding;
use embassy_rp::pac;
use embassy_rp::pac::dma::vals::TreqSel;
use embassy_rp::peripherals::{PIN_4, PWM_SLICE2};
use embassy_rp::pwm::{Config as PwmConfig, Pwm, Slice};
use embassy_time::Timer;
use embedded_hal_1::pwm::SetDutyCycle;
use log::{error, info};

const WS2812_BIT_HZ: u32 = 800_000;

pub struct LedManager<'d> {
    pwm: Pwm<'d>,
    slice: usize,
    dma: Channel<'d>,
    wrap_dreq: TreqSel,
    n_leds: usize,
    t_on: u16,
    t_off: u16,
    buff: &'d mut [u16],
}

impl<'d> LedManager<'d> {
    pub async fn new<D: ChannelInstance>(
        slice: Peri<'d, PWM_SLICE2>,
        pin: Peri<'d, PIN_4>,
        dma: Peri<'d, D>,
        irq: impl Binding<D::Interrupt, embassy_rp::dma::InterruptHandler<D>> + 'd,
        n_leds: usize,
        buff: &'d mut [u16],
    ) -> Self {
        assert!(buff.len() >= Self::min_buffer_size(n_leds));

        // GP4 = PWM slice 2, canale A — 800 kHz (1.25 µs per bit WS2812)
        let clk = clk_sys_freq();
        let top = ((clk + WS2812_BIT_HZ / 2) / WS2812_BIT_HZ - 1) as u16;

        let mut config = PwmConfig::default();
        config.top = top;
        config.compare_a = 0;
        config.compare_b = 0;

        let slice_num = slice.number();
        let pwm = Pwm::new_output_a(slice, pin, config);

        let t_on = (top * 10) / 13;
        let t_off = top / 4;

        // Keep first and last bytes empty
        *buff.first_mut().unwrap() = 0;
        *buff.last_mut().unwrap() = 0;

        let mut slf = Self {
            pwm,
            slice: slice_num,
            dma: Channel::new(dma, irq),
            wrap_dreq: pwm_wrap_dreq(slice_num),
            t_on,
            t_off,
            n_leds,
            buff,
        };

        slf.all_off();
        slf.refresh().await;
        slf
    }

    pub async fn refresh(&mut self) {
        //for c in self.buff.iter() {
        //    self.pwm.set_duty_cycle(*c).unwrap();
        //}
        let cc = pac::PWM.ch(self.slice).cc().as_ptr() as *mut u16;
        unsafe {
            self.dma
                .write(self.buff as *const [u16], cc, self.wrap_dreq, false)
                .await;
        }
        //self.pwm.set_duty_cycle(0).unwrap();
        Timer::after_micros(100).await;
    }

    pub fn set_led(&mut self, index: usize, c: impl Into<Color>) {
        assert!(index < self.led_count());
        let offset = 24 * index; // skip first byte
        let Color { r, g, b } = c.into();

        for (j, c) in [g, r, b].iter().enumerate() {
            for i in 0..8 {
                self.buff[offset + j * 8 + i] = if c & (1 << (7 - i)) != 0 {
                    self.t_on
                } else {
                    self.t_off
                };
            }
        }
    }

    pub fn all_off(&mut self) {
        let n = self.buff.len() - 1;
        self.buff[1..n].fill(self.t_off);
        self.buff[n] = 0;
    }

    pub const fn led_count(&self) -> usize {
        self.n_leds
    }

    pub const fn min_buffer_size(n_leds: usize) -> usize {
        // Reserve first and last byte for the value 0, so that there are no glitches
        n_leds * 24 + 2
    }
}

fn pwm_wrap_dreq(slice: usize) -> TreqSel {
    TreqSel::from(0x18 + slice as u8)
}
