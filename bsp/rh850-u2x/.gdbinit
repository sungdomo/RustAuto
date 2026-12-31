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
break _default_exception_handler

define rustauto-regs
  printf "=== RH850 Key Registers ===\n"
  info registers r3 r4 r5 r10 r30 r31 pc psw eiic feic eipc fepc
end
document rustauto-regs
Inspect RH850 stack (r3/sp), gp (r4), tp (r5), return/vector ID (r10), ep (r30), lp (r31), pc, psw, and exception cause/PC registers (eiic, feic, eipc, fepc).
end

define rustauto-mailbox
  printf "=== RH850/U2B HIL_MAILBOX @ 0xFDE00000 (64B) ===\n"
  x/16wx 0xFDE00000
end
document rustauto-mailbox
Dump the 64-byte RH850/U2B RAM-only HIL_MAILBOX in LOCAL_RAM (0xFDE00000).
end

define rustauto-rtt
  printf "=== SEGGER RTT Console (_SEGGER_RTT) ===\n"
  set $rtt_cb = (unsigned int *)&_SEGGER_RTT
  set $rtt_buf = *(unsigned int *)($rtt_cb + 7)
  set $rtt_size = *(unsigned int *)($rtt_cb + 8)
  set $rtt_wr = *(unsigned int *)($rtt_cb + 9)
  set $rtt_rd = *(unsigned int *)($rtt_cb + 10)
  printf "CB=0x%08x buf=0x%08x size=%u wr=%u rd=%u\n", (unsigned int)$rtt_cb, $rtt_buf, $rtt_size, $rtt_wr, $rtt_rd
  if $rtt_size > 0 && $rtt_wr != $rtt_rd
    if $rtt_wr > $rtt_rd
      printf "%.*s\n", ($rtt_wr - $rtt_rd), (const char *)($rtt_buf + $rtt_rd)
    else
      printf "%.*s", ($rtt_size - $rtt_rd), (const char *)($rtt_buf + $rtt_rd)
      if $rtt_wr > 0
        printf "%.*s", $rtt_wr, (const char *)$rtt_buf
      end
      printf "\n"
    end
  else
    printf "(empty)\n"
  end
end
document rustauto-rtt
Inspect and dump buffered target console output from the _SEGGER_RTT ring buffer.
end

# Load RustAuto Python GDB decoders (rustauto-csa, rustauto-trap, rustauto-exc, rustauto-watch)
# and auto-register Rust (lib/rustlib/etc/gdb_lookup.py) + C++17 (rustauto-cxx) pretty-printers.
# To allow GDB to auto-load local scripts or toolchain printers when launching gdb-multiarch
# directly (or use the bundled `rust-gdb` wrapper), add to ~/.gdbinit:
#   add-auto-load-safe-path /path/to/rustauto/lib/rustlib/etc
# If gdb-multiarch is built without Python support, GDB prints a warning below while
# rustauto-regs, rustauto-mailbox, rustauto-rtt, and default breakpoints above remain active.
python
import os
_candidates = [
    "bsp/common/rustauto_gdb.py",
    os.path.join(os.path.dirname(os.path.abspath("bsp/rh850-u2x/.gdbinit")), "..", "common", "rustauto_gdb.py"),
    os.path.join(os.environ.get("RUSTAUTO_PREFIX", ""), "share", "rustauto", "bsp", "common", "rustauto_gdb.py"),
    os.path.join(os.environ.get("RUSTAUTO_TOOLCHAIN_DIR", ""), "share", "rustauto", "bsp", "common", "rustauto_gdb.py"),
]
_loaded = False
for _path in _candidates:
    if _path and os.path.isfile(_path):
        with open(_path, "rb") as _fh:
            exec(compile(_fh.read(), _path, "exec"), globals())
        _loaded = True
        break
if not _loaded:
    print("WARNING: RustAuto GDB Python helper (bsp/common/rustauto_gdb.py) not found (rustauto-regs remains available)")
end
