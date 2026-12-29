# `cargo-peripheral-demo` — TriCore & RH850 Native Peripheral HAL Starter

This `#![no_std]` starter firmware exercises RustAuto's zero-dependency native
peripheral drivers on both Infineon AURIX (TC3xx / TC4xx) and Renesas RH850/U2x:

1. **System Timer**: `rustauto_tricore::stm::Stm` (`STM0`) or `rustauto_rh850::ostm::Ostm` (`OSTM0`)
2. **GPIO / Pin Mux**: `gpio::PortPin` + `gpio::OutputPin` atomic toggle
3. **UART Logging**: `asclin::AsclinUart` (`ASCLIN0`) or `rlin3::Rlin3Uart` (`RLIN30`) via `core::fmt::Write`
4. **CAN-FD Loopback**: `mcmcan::McmcanNode` (`CAN0.N0`) or `rscfd::RscfdChannel` (`RSCFD0.CH0`) sending a 16-byte CAN-FD frame with BRS enabled

## Clock Prerequisites

Drivers never hardcode a crystal frequency. Before calling peripheral `init()`,
ensure system clocks are configured (for example via `rustauto_tricore::clock`
or `rustauto_rh850::clock` / `bringup-clock-default`) and pass the active
peripheral bus clock frequencies to the driver configs:

- **AURIX TC3xx / TC4xx**:
  - `f_STM = 100 MHz` (`BusDividerConfig::TC3XX_300MHZ` / `TC4XX_400MHZ`)
  - `f_ASCLINF = 100 MHz`
  - `f_MCAN = 80 MHz`
- **Renesas RH850/U2x**:
  - `PCLK` (`OSTM0`, `RLIN30`) = `80 MHz`
  - `CLK_CAN` (`RSCFD0`) = `80 MHz`

## Pin-Mux Prerequisites

Board-specific pin routing must match your evaluation kit schematic:

- **AURIX TC3xx / TC4xx** (e.g., TriBoard / Lite Kit):
  - LED: `P33.4` (`PinMode::OutputPushPull`)
  - `ASCLIN0` TX: `P14.0` (`PinMode::Alt2PushPull`), RX: `P14.1` (`PinMode::InputFloating`, `IOCR.ALTI = 0`)
  - `CAN0.N0`: internal loopback mode (`loopback: true`) requires no external transceiver pins
- **Renesas RH850/U2x** (e.g., U2A / U2B Starter Kit):
  - Unlock port configuration with `gpio::with_port_write_enabled(0xFFFF_FFFF, || { ... })`
  - LED: `P0_0` (`into_output`)
  - `RLIN30` TX/RX: configure `AltFunction` on board UART pins before `Rlin3Uart::init`
  - `RSCFD0.CH0`: internal loopback mode (`loopback: true`) requires no external transceiver pins

## Building

```bash
# TriCore TC3xx (TC1.6.2)
cargo build --offline --release --target tricore-tc162-unknown-none-eabi

# TriCore TC4xx (TC1.8)
cargo build --offline --release --target tricore-tc18-unknown-none-eabi

# RH850/U2x (RH850G4MH)
cargo build --offline --release --target rh850-g4mh-unknown-none-eabi

# Optional embedded-hal 1.0 bridge (requires crates.io or vendored embedded-hal)
cargo build --release --features embedded-hal --target tricore-tc162-unknown-none-eabi
```
