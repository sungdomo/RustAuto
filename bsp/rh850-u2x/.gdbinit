# RustAuto GDB Starter Init — Renesas RH850/U2x (G3M / G4MH)
#
# Quick start with Renesas E2 / Segger J-Link GDB Server on port 2331:
#   gdb-multiarch -x bsp/rh850-u2x/.gdbinit <path/to/firmware.elf>
#
# Automated RAM-only HIL execution:
#   python3 scripts/hil-u2b24e.py --elf <path/to/ram-hil.elf> --backend gdb --gdb-target localhost:2331

set pagination off
set confirm off
set print pretty on
set disassemble-next-line auto

target remote localhost:2331

break rust_main
break _halt

define rustauto-regs
  printf "=== RH850 Key Registers ===\n"
  info registers r3 r4 r5 r10 r30 r31 pc psw
end
document rustauto-regs
Inspect RH850 stack (r3/sp), gp (r4), tp (r5), return (r10), ep (r30), lp (r31), pc, and psw.
end

define rustauto-mailbox
  printf "=== RH850/U2B HIL_MAILBOX @ 0xFDE00000 (64B) ===\n"
  x/16wx 0xFDE00000
end
document rustauto-mailbox
Dump the 64-byte RH850/U2B RAM-only HIL_MAILBOX in LOCAL_RAM (0xFDE00000).
end
