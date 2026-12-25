# `cargo-nostd-demo`

Offline, zero-dependency `#![no_std]` Cargo example targeting all four RustAuto bare-metal TriCore and RH850 targets (`panic = "abort"`).

## Target & BSP Mapping

`build.rs` automatically assembles the target-matched BSP startup file into `OUT_DIR/start.o` using the toolchain's `llvm-mc` (or `clang`), and `.cargo/config.toml` supplies the matching linker script:

| Target Triple | Linker Script | Startup Assembly | ELF `e_flags` |
| :--- | :--- | :--- | :---: |
| `tricore-tc162-unknown-none-eabi` | `../../bsp/tricore-tc3xx/qemu-testboard.x` | `../../bsp/tricore-tc3xx/start_qemu.s` (`tc37x`) | `0x100000` |
| `tricore-tc18-unknown-none-eabi` | `../../bsp/tricore-tc4xx/memory.x` | `../../bsp/tricore-tc4xx/start.s` (`tc49x`) | `0x80000` |
| `rh850-g3m-unknown-none-eabi` | `../../bsp/rh850-u2x/memory.x` | `../../bsp/rh850-u2x/start.s` (`rh850g3m`) | `0x101501` |
| `rh850-g4mh-unknown-none-eabi` | `../../bsp/rh850-u2x/memory.x` | `../../bsp/rh850-u2x/start.s` (`rh850g4mh`) | `0x301501` |

## Prerequisites

From an extracted RustAuto release archive, install and register the toolchain with `rustup`:

```bash
./scripts/install-release.sh --link rustauto
```

Or from a source checkout:

```bash
make install-toolchain
./scripts/install-toolchain.sh --link rustauto
```

## Build Commands

Using the linked `rustauto` toolchain:

```bash
cargo +rustauto build --offline --release --target tricore-tc162-unknown-none-eabi
cargo +rustauto build --offline --release --target tricore-tc18-unknown-none-eabi
cargo +rustauto build --offline --release --target rh850-g3m-unknown-none-eabi
cargo +rustauto build --offline --release --target rh850-g4mh-unknown-none-eabi
```

Without `rustup` linking (pointing directly at an installed toolchain prefix):

```bash
RUSTC=/path/to/toolchain/bin/rustc \
  cargo build --offline --release --target tricore-tc162-unknown-none-eabi
```

Expected return value of `rust_main()` is `76`.
