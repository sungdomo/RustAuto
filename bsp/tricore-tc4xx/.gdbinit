# RustAuto GDB Starter Init — Infineon AURIX TC4xx (TC1.8)
#
# Quick start with hardware GDB server (e.g. J-Link / OpenOCD on port 2331):
#   gdb-multiarch -x bsp/tricore-tc4xx/.gdbinit <path/to/firmware.elf>

set pagination off
set confirm off
set print pretty on
set disassemble-next-line auto

target remote localhost:2331

break rust_main
break _halt
break _default_trap_handler
break _default_hv_trap_handler

define rustauto-regs
  printf "=== TriCore TC1.8 Key Registers ===\n"
  info registers d2 d14 d15 a0 a1 a8 a9 a10 a11 pc psw pcxi fcx lcx
end
document rustauto-regs
Inspect TriCore TC1.8 return register (d2), trap class/TIN (d14/d15), SDA bases (a0/a1/a8/a9), stack (a10), return addr (a11), and CSA registers.
end

define rustauto-mailbox
  printf "=== TC4xx RAM HIL Mailbox @ 0x70030000 (128B) ===\n"
  x/32wx 0x70030000
end
document rustauto-mailbox
Dump the 128-byte TC4xx RAM-only HIL mailbox in DSPR0 (0x70030000).
end
