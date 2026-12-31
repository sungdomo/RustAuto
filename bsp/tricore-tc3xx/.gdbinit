# RustAuto GDB Starter Init — Infineon AURIX TC3xx (TC1.6.2)
#
# Quick start with QEMU:
#   Terminal 1: RUSTAUTO_GDB=1 cargo +rustauto run --target tricore-tc162-unknown-none-eabi
#   Terminal 2: gdb-multiarch -x bsp/tricore-tc3xx/.gdbinit <path/to/firmware.elf>

set pagination off
set confirm off
set print pretty on
set disassemble-next-line auto
set $rustauto_tc18 = 0

# Connect to rustauto-runner QEMU GDB stub (default tcp::1234)
# Override for hardware probe (e.g. J-Link / OpenOCD on port 2331):
#   target remote localhost:2331
target remote localhost:1234

# Break at entry / main, halt, and default trap handler
break rust_main
break _halt
break _default_trap_handler

define rustauto-regs
  printf "=== TriCore TC1.6.2 Key Registers ===\n"
  info registers d2 d14 d15 a0 a1 a8 a9 a10 a11 pc psw pcxi fcx lcx
end
document rustauto-regs
Inspect TriCore return register (d2), trap class/TIN (d14/d15), SDA bases (a0/a1/a8/a9), stack (a10), return addr (a11), and CSA state.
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
# rustauto-regs, rustauto-rtt, and default breakpoints above remain active.
python
import os
_candidates = [
    "bsp/common/rustauto_gdb.py",
    os.path.join(os.path.dirname(os.path.abspath("bsp/tricore-tc3xx/.gdbinit")), "..", "common", "rustauto_gdb.py"),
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
