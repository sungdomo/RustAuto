#![no_std]
#![no_main]

use core::panic::PanicInfo;

unsafe extern "C" {
    fn _halt() -> !;
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    // SAFETY: `_halt` is the BSP terminal halt symbol reached on fatal exit.
    unsafe { _halt() }
}

/// Portable helper demonstrating optional `embedded-hal` 1.0 trait usage.
#[cfg(all(
    feature = "embedded-hal",
    any(target_arch = "tricore", target_arch = "rh850")
))]
fn pulse_led_with_ehal<D, P>(delay: &mut D, led: &mut P)
where
    D: embedded_hal::delay::DelayNs,
    P: embedded_hal::digital::OutputPin,
{
    let _ = led.set_high();
    delay.delay_ms(1);
    let _ = led.set_low();
}

#[cfg(target_arch = "tricore")]
fn run_tricore_peripherals() -> u32 {
    use core::fmt::Write as _;
    use rustauto_tricore::asclin::{AsclinConfig, AsclinUart};
    use rustauto_tricore::endinit;
    use rustauto_tricore::gpio::{PinMode, PinState, PortPin};
    use rustauto_tricore::mcmcan::{CanFdFrame, CanId, McmcanConfig, McmcanNode};
    use rustauto_tricore::stm::{Stm, StmConfig};

    // Active peripheral clocks supplied explicitly from board clock configuration.
    const STM_CLK_HZ: u32 = 100_000_000;
    const ASCLIN_CLK_HZ: u32 = 100_000_000;
    const CAN_CLK_HZ: u32 = 80_000_000;

    // 1. Initialize STM0 system timer.
    let stm_cfg = if cfg!(target_feature = "tc18") {
        StmConfig::tc4xx(0, STM_CLK_HZ)
    } else {
        StmConfig::tc3xx(0, STM_CLK_HZ)
    };
    // SAFETY: `stm_cfg` targets the silicon's `STM0` MMIO block at `STM_CLK_HZ`.
    let stm = match unsafe { Stm::from_config(stm_cfg) } {
        Ok(s) => s,
        Err(e) => return e.code(),
    };

    // 2. Configure LED pin P33.4 and UART0 TX/RX pins P14.0 / P14.1.
    let led_pin = if cfg!(target_feature = "tc18") {
        PortPin::tc4xx(33, 4)
    } else {
        PortPin::tc3xx(33, 4)
    };
    let Ok(led_pin) = led_pin else {
        return 10;
    };
    // SAFETY: Exclusive ownership of board LED pin P33.4.
    let led = unsafe {
        if cfg!(target_feature = "tc18") {
            led_pin.into_tc4xx_output(PinState::Low)
        } else {
            led_pin.into_tc3xx_output(PinState::Low)
        }
    };

    if let Ok(tx_pin) = if cfg!(target_feature = "tc18") {
        PortPin::tc4xx(14, 0)
    } else {
        PortPin::tc3xx(14, 0)
    } {
        // SAFETY: P14.0 routes ASCLIN0 TX (Alt2 push-pull) on AURIX TriBoard/Lite Kit.
        unsafe {
            if cfg!(target_feature = "tc18") {
                tx_pin.configure_tc4xx(PinMode::Alt2PushPull);
            } else {
                tx_pin.configure_tc3xx(PinMode::Alt2PushPull);
            }
        }
    }

    // Toggle LED with bounded STM delay.
    led.toggle();
    let _ = stm.try_delay_us(100);
    led.toggle();

    #[cfg(feature = "embedded-hal")]
    {
        let mut stm_ehal = stm;
        let mut led_ehal = led;
        pulse_led_with_ehal(&mut stm_ehal, &mut led_ehal);
    }

    // 3. Initialize ASCLIN0 UART at 115200 8N1 (internal loopback enabled for bench safety).
    let uart_cfg = if cfg!(target_feature = "tc18") {
        AsclinConfig::tc4xx_8n1(0, ASCLIN_CLK_HZ, 115_200).with_loopback(true)
    } else {
        AsclinConfig::tc3xx_8n1(0, ASCLIN_CLK_HZ, 115_200).with_loopback(true)
    };
    // SAFETY: On TC3xx, `CLC` writes require CPU0 ENDINIT unlocked; on TC4xx, module PROT must allow Config.
    let uart_res = unsafe {
        if cfg!(target_feature = "tc18") {
            AsclinUart::init(&uart_cfg)
        } else {
            endinit::tc3xx::with_cpu_endinit_unlocked(0, || AsclinUart::init(&uart_cfg))
        }
    };
    if let Ok(mut uart) = uart_res {
        let _ = writeln!(uart, "RustAuto TriCore peripheral HAL ready");
    }

    // 4. Initialize MCMCAN CAN0.N0 in CAN-FD internal loopback mode (500 kbps / 2 Mbps).
    let can_cfg = if cfg!(target_feature = "tc18") {
        McmcanConfig::tc4xx_canfd(0, 0, CAN_CLK_HZ, 500_000, 2_000_000).with_loopback(true)
    } else {
        McmcanConfig::tc3xx_canfd(0, 0, CAN_CLK_HZ, 500_000, 2_000_000).with_loopback(true)
    };
    // SAFETY: `can_cfg` targets `CAN0.N0` in internal loopback mode.
    let _can = unsafe {
        if cfg!(target_feature = "tc18") {
            McmcanNode::init(&can_cfg)
        } else {
            endinit::tc3xx::with_cpu_endinit_unlocked(0, || McmcanNode::init(&can_cfg))
        }
    };
    let payload = [0xA5u8; 16];
    match CanFdFrame::new_fd(CanId::Standard(0x123), &payload, true) {
        Ok(frame) => frame.len() as u32,
        Err(e) => e.code(),
    }
}

#[cfg(target_arch = "rh850")]
fn run_rh850_peripherals() -> u32 {
    use core::fmt::Write as _;
    use rustauto_rh850::gpio::{AltFunction, PinState, PortPin, with_port_write_enabled};
    use rustauto_rh850::ostm::{Ostm, OstmConfig, ostm_base};
    use rustauto_rh850::rlin3::{Rlin3Config, Rlin3Uart};
    use rustauto_rh850::rscfd::{CanFdFrame, CanId, RSCFD0_BASE, RscfdChannel, RscfdConfig};

    // Active peripheral clocks supplied explicitly from board clock configuration.
    const PCLK_HZ: u32 = 80_000_000;
    const CAN_CLK_HZ: u32 = 80_000_000;

    // 1. Initialize OSTM0 in free-running mode.
    let ostm_cfg = OstmConfig::free_running(ostm_base(0), PCLK_HZ);
    // SAFETY: `ostm_cfg` targets RH850/U2x `OSTM0` at `PCLK_HZ`.
    let ostm = match unsafe { Ostm::init(&ostm_cfg) } {
        Ok(t) => t,
        Err(e) => return e.code(),
    };

    // 2. Configure LED pin P0_0 and RLIN30 TX pin P0_2 under PKCPROT/PWE write guard.
    let Ok(led_pin) = PortPin::group(0, 0) else {
        return 10;
    };
    // SAFETY: Supervisor privilege on RH850/U2x with exclusive ownership of P0_0 and P0_2.
    let led = unsafe {
        with_port_write_enabled(0xFFFF_FFFF, || {
            if let Ok(tx_pin) = PortPin::group(0, 2) {
                tx_pin.configure_alt(AltFunction::Alt2, false);
            }
            led_pin.into_output(PinState::Low)
        })
    };

    led.toggle();
    let _ = ostm.try_delay_us(100);
    led.toggle();

    #[cfg(feature = "embedded-hal")]
    {
        let mut ostm_ehal = ostm;
        let mut led_ehal = led;
        pulse_led_with_ehal(&mut ostm_ehal, &mut led_ehal);
    }

    // 3. Initialize RLIN30 UART at 115200 8N1 and write startup banner.
    let uart_cfg = Rlin3Config::instance_8n1(0, PCLK_HZ, 115_200);
    // SAFETY: `uart_cfg` targets RH850/U2x `RLIN30` at `PCLK_HZ`.
    if let Ok(mut uart) = unsafe { Rlin3Uart::init(&uart_cfg) } {
        let _ = writeln!(uart, "RustAuto RH850 peripheral HAL ready");
    }

    // 4. Initialize RSCFD0 channel 0 in CAN-FD internal loopback mode (500 kbps / 2 Mbps).
    let can_cfg =
        RscfdConfig::new_canfd(RSCFD0_BASE, 0, CAN_CLK_HZ, 500_000, 2_000_000).with_loopback(true);
    // SAFETY: `can_cfg` targets RH850/U2x `RSCFD0.CH0` in internal loopback mode.
    let _can = unsafe { RscfdChannel::init(&can_cfg) };
    let payload = [0x5Au8; 16];
    match CanFdFrame::new_fd(CanId::Standard(0x123), &payload, true) {
        Ok(frame) => frame.len() as u32,
        Err(e) => e.code(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    #[cfg(target_arch = "tricore")]
    {
        run_tricore_peripherals()
    }
    #[cfg(target_arch = "rh850")]
    {
        run_rh850_peripherals()
    }
    #[cfg(not(any(target_arch = "tricore", target_arch = "rh850")))]
    {
        0
    }
}
