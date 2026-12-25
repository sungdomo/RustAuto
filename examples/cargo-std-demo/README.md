# `cargo-std-demo`

Offline, zero-dependency Cargo example exercising full target `std` (`Vec`, `HashMap`, `Mutex`, `format!`/`println!`) and Rust `panic = "unwind"` (`catch_unwind` with LIFO `Drop` verification) across all four `*-unknown-rustauto-eabi` targets.

Each `*-unknown-rustauto-eabi` target ships self-contained `crt0.o`, `libc.a`, `libm.a`, `libunwind.a`, and `default.ld` inside the toolchain sysroot.

## Supported Targets

| Target Triple | Family | ELF `e_flags` |
| :--- | :--- | :---: |
| `tricore-tc162-unknown-rustauto-eabi` | TriCore 1.6.2 (`tc37x`) | `0x100000` |
| `tricore-tc18-unknown-rustauto-eabi` | TriCore 1.8 (`tc49x`) | `0x80000` |
| `rh850-g3m-unknown-rustauto-eabi` | RH850 G3M (`rh850g3m`) | `0x101501` |
| `rh850-g4mh-unknown-rustauto-eabi` | RH850 G4MH (`rh850g4mh`) | `0x301501` |

## Prerequisites

From an extracted full RustAuto release archive, install and register the toolchain with `rustup`:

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
cargo +rustauto build --offline --release --target tricore-tc162-unknown-rustauto-eabi
cargo +rustauto build --offline --release --target tricore-tc18-unknown-rustauto-eabi
cargo +rustauto build --offline --release --target rh850-g3m-unknown-rustauto-eabi
cargo +rustauto build --offline --release --target rh850-g4mh-unknown-rustauto-eabi
```

Without `rustup` linking (pointing directly at an installed toolchain prefix):

```bash
RUSTC=/path/to/toolchain/bin/rustc \
  cargo build --offline --release --target tricore-tc162-unknown-rustauto-eabi
```

Expected exit code of `main()` is `66`.
