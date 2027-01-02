# GENERATED FILE -- DO NOT EDIT DIRECTLY.
# Template:   bsp/common/gdb/bsp_gdbinit.gdb.in
# Parameters: bsp/common/gdb/targets.json
# Regenerate: python3 scripts/gen-bsp-gdbinit.py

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

define rustauto-connect
  if $argc > 1
    printf "Usage: rustauto-connect [host:port]\n"
  else
    if $argc == 1
      target remote $arg0
    else
      target remote localhost:2331
    end
    break rust_main
    break _halt
    break _default_exception_handler
  end
end
document rustauto-connect
Connect (or reconnect) to the remote GDB server (default: localhost:2331) and set entry/exception breakpoints.
Usage: rustauto-connect [host:port]
end

# Load RustAuto Python GDB decoders (rustauto-csa, rustauto-trap, rustauto-exc, rustauto-watch, rustauto-svd)
# and auto-register Rust (lib/rustlib/etc/gdb_lookup.py) + C++17 (rustauto-cxx) pretty-printers.
# To allow GDB to auto-load local scripts or toolchain printers when launching gdb-multiarch
# directly (or use the bundled `rust-gdb` wrapper), add to ~/.gdbinit:
#   add-auto-load-safe-path /path/to/rustauto/lib/rustlib/etc
# If gdb-multiarch is built without Python support, GDB prints a warning below while
# rustauto-regs, rustauto-mailbox, rustauto-rtt, and rustauto-connect above remain active.
python
import gdb
import os
import shutil


def _rustauto_find_helper():
    _candidates = []
    _seen = set()

    def _add_walk(start_dir):
        if not start_dir:
            return
        cur = os.path.abspath(start_dir)
        while cur and cur not in _seen:
            _seen.add(cur)
            _candidates.append(os.path.join(cur, "bsp", "common", "rustauto_gdb.py"))
            _candidates.append(
                os.path.join(cur, "share", "rustauto", "bsp", "common", "rustauto_gdb.py")
            )
            parent = os.path.dirname(cur)
            if parent == cur:
                break
            cur = parent

    # 1. Explicit toolchain environment prefixes (highest trust).
    for _env_key in ("RUSTAUTO_PREFIX", "RUSTAUTO_TOOLCHAIN_DIR"):
        _prefix = os.environ.get(_env_key, "").strip()
        if _prefix:
            _candidates.append(
                os.path.join(_prefix, "share", "rustauto", "bsp", "common", "rustauto_gdb.py")
            )
            _candidates.append(os.path.join(_prefix, "bsp", "common", "rustauto_gdb.py"))

    # 2. Sourced .gdbinit directory upward walk.
    try:
        if os.path.isdir("/proc/self/fd"):
            for _fd in os.listdir("/proc/self/fd"):
                try:
                    _target = os.readlink(os.path.join("/proc/self/fd", _fd))
                except OSError:
                    continue
                if _target.endswith(".gdbinit"):
                    _add_walk(os.path.dirname(os.path.abspath(_target)))
                    _add_walk(os.path.dirname(os.path.realpath(_target)))
    except Exception:
        pass

    try:
        if os.path.isfile("/proc/self/cmdline"):
            with open("/proc/self/cmdline", "rb") as _cmd_fh:
                _argv = [
                    a.decode("utf-8", "surrogateescape")
                    for a in _cmd_fh.read().split(b"\0")
                    if a
                ]
            for _i, _arg in enumerate(_argv):
                _script = None
                if _arg in ("-x", "--command") and _i + 1 < len(_argv):
                    _script = _argv[_i + 1]
                elif _arg.startswith("-x="):
                    _script = _arg[3:]
                elif _arg.startswith("--command="):
                    _script = _arg[10:]
                elif _arg.endswith(".gdbinit"):
                    _script = _arg
                if _script:
                    _add_walk(os.path.dirname(os.path.abspath(_script)))
                    _add_walk(os.path.dirname(os.path.realpath(_script)))
    except Exception:
        pass

    # 3. Toolchain prefixes discovered via rust-gdb / rustc on PATH.
    for _tool in ("rust-gdb", "rustc"):
        _bin = shutil.which(_tool)
        if _bin:
            for _resolved in (_bin, os.path.realpath(_bin)):
                _prefix = os.path.dirname(os.path.dirname(os.path.abspath(_resolved)))
                _candidates.append(
                    os.path.join(_prefix, "share", "rustauto", "bsp", "common", "rustauto_gdb.py")
                )
                _candidates.append(os.path.join(_prefix, "bsp", "common", "rustauto_gdb.py"))

    # 4. Fallback: walk upward from loaded ELF directory and CWD.
    try:
        _prog = gdb.current_progspace()
        _prog_file = _prog.filename if _prog is not None else None
        if _prog_file:
            _add_walk(os.path.dirname(os.path.abspath(_prog_file)))
            _add_walk(os.path.dirname(os.path.realpath(_prog_file)))
    except Exception:
        pass

    _add_walk(os.getcwd())

    for _path in _candidates:
        if _path and os.path.isfile(_path):
            return _path
    return None


_helper_path = _rustauto_find_helper()
if _helper_path:
    with open(_helper_path, "rb") as _fh:
        exec(compile(_fh.read(), _helper_path, "exec"), globals())
else:
    print("WARNING: RustAuto GDB Python helper (bsp/common/rustauto_gdb.py) not found (rustauto-regs remains available)")
end

# Attempt initial remote connection last so connection failures never abort helper registration.
python
import gdb

_prev_timeout = None
_had_timeout = False
try:
    _prev_timeout = gdb.parameter("tcp connect-timeout")
    _had_timeout = True
    gdb.execute("set tcp connect-timeout 1")
except gdb.error:
    pass

try:
    gdb.execute("rustauto-connect")
except gdb.error as _err:
    gdb.write(
        "WARNING: Could not connect to remote GDB server on localhost:2331 ("
        + str(_err)
        + ").\n"
        + "         All RustAuto commands and pretty-printers remain loaded.\n"
        + "         Start the GDB server and run 'rustauto-connect' (or 'rustauto-connect host:port').\n"
    )
finally:
    if _had_timeout:
        try:
            _restore = "unlimited" if _prev_timeout is None else str(_prev_timeout)
            gdb.execute("set tcp connect-timeout " + _restore)
        except gdb.error:
            pass
end
