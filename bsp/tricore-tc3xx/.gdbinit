# RustAuto GDB Starter Init — Infineon AURIX TC3xx (TC1.6.2)
#
# Quick start with QEMU:
#   Terminal 1: RUSTAUTO_GDB=1 cargo +rustauto run --target tricore-tc162-unknown-none-eabi
#   Terminal 2: gdb-multiarch -x bsp/tricore-tc3xx/.gdbinit <path/to/firmware.elf>

set pagination off
set confirm off
set print pretty on
set disassemble-next-line auto

# Connect to rustauto-runner QEMU GDB stub (default tcp::1234)
# Override for hardware probe (e.g. J-Link / OpenOCD on port 2331):
#   target remote localhost:2331
target remote localhost:1234

# Break at entry / main and halt symbol
break rust_main
break _halt

define rustauto-regs
  printf "=== TriCore TC1.6.2 Key Registers ===\n"
  info registers d2 a0 a1 a8 a9 a10 a11 pc psw pcxi fcx lcx
end
document rustauto-regs
Inspect TriCore return register (d2), SDA bases (a0/a1/a8/a9), stack (a10), return addr (a11), and CSA state.
end
