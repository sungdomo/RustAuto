"""Shared QEMU trace streaming parsers, incremental log tailers, and subprocess runners.

Supports both TriCore (`PC:` / `GPR D00:` -> `D2`) and RH850 (`pc=0x` / `r10=0x` -> `R10`)
QEMU `-d cpu` trace logs with bounded 32 MiB incremental log reading and deterministic
process cleanup.
"""

from __future__ import annotations

from collections.abc import Callable
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

__all__ = [
    "MAX_TRACE_LOG_BYTES",
    "TRACE_READ_CHUNK_BYTES",
    "TraceStreamParser",
    "TraceLogTailer",
    "parse_d2_at_pc",
    "find_qemu_rh850",
    "Rh850TraceStreamParser",
    "Rh850TraceLogTailer",
    "parse_r10_at_pc",
    "run_qemu_tricore",
    "run_qemu_rh850",
]

MAX_TRACE_LOG_BYTES = 32 * 1024 * 1024
TRACE_READ_CHUNK_BYTES = 64 * 1024


def _extract_tricore_d2(stripped_line: str) -> int | None:
    if not stripped_line.startswith("GPR D00:"):
        return None
    cols = stripped_line[8:].split()
    if len(cols) >= 4 and all(len(c) == 8 for c in cols[:4]):
        try:
            return int(cols[2], 16)
        except ValueError:
            return None
    return None


def _extract_rh850_r10(stripped_line: str) -> int | None:
    if "r10=0x" not in stripped_line:
        return None
    pos = stripped_line.find("r10=0x") + 6
    if pos + 8 <= len(stripped_line):
        try:
            return int(stripped_line[pos : pos + 8], 16)
        except ValueError:
            return None
    return None


class _TraceStreamParser:
    """Parameterized stateful streaming line parser for QEMU `-d cpu` trace logs."""

    def __init__(
        self,
        pc_marker: str,
        pc_prefix: str,
        extract_value: Callable[[str], int | None],
    ) -> None:
        self._pc_marker = pc_marker
        self._prefix = pc_prefix
        self._prefix_len = len(pc_prefix)
        self._extract_value = extract_value
        self._in_target = False
        self._carry = ""
        self.value: int | None = None

    def feed(self, chunk: str) -> int | None:
        if not chunk:
            return self.value
        if self._carry:
            chunk = self._carry + chunk
            self._carry = ""
        last_nl = chunk.rfind("\n")
        if last_nl == -1:
            self._carry = chunk
            return self.value
        complete = chunk[:last_nl]
        self._carry = chunk[last_nl + 1 :]

        prefix = self._prefix
        in_target = self._in_target
        if not in_target and prefix not in complete:
            return self.value

        pc_marker = self._pc_marker
        prefix_len = self._prefix_len
        extract_value = self._extract_value
        value = self.value
        for line in complete.split("\n"):
            t = line.strip()
            if t.startswith(pc_marker):
                in_target = t.startswith(prefix) and (
                    len(t) == prefix_len or t[prefix_len].isspace()
                )
                continue
            if in_target:
                extracted = extract_value(t)
                if extracted is not None:
                    value = extracted
        self._in_target = in_target
        self.value = value
        return value


class _TraceLogTailer:
    """Managed incremental reader for a growing QEMU `-d cpu` trace file."""

    def __init__(
        self,
        log_path: str,
        parser: _TraceStreamParser,
        max_bytes: int = MAX_TRACE_LOG_BYTES,
        chunk_size: int = TRACE_READ_CHUNK_BYTES,
    ) -> None:
        self.log_path = log_path
        self.max_bytes = max_bytes
        self.chunk_size = chunk_size
        self.parser = parser
        self.bytes_read = 0
        self._fh = None

    def __enter__(self) -> _TraceLogTailer:
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        self.close()

    def close(self) -> None:
        if self._fh is not None:
            try:
                self._fh.close()
            finally:
                self._fh = None

    def drain(self) -> int | None:
        if self._fh is None:
            try:
                self._fh = open(self.log_path, "rb")
            except FileNotFoundError:
                return self.parser.value
        while self.bytes_read < self.max_bytes:
            to_read = min(self.chunk_size, self.max_bytes - self.bytes_read)
            raw = self._fh.read(to_read)
            if not raw:
                break
            self.bytes_read += len(raw)
            self.parser.feed(raw.decode("utf-8", errors="ignore"))
            if self.parser.value is not None:
                break
        return self.parser.value


class TraceStreamParser(_TraceStreamParser):
    """Stateful streaming line parser for QEMU `-d cpu` TriCore trace logs."""

    def __init__(self, target_pc: int) -> None:
        super().__init__(
            pc_marker="PC:",
            pc_prefix=f"PC: {target_pc:08x}",
            extract_value=_extract_tricore_d2,
        )

    @property
    def d2_value(self) -> int | None:
        return self.value

    @d2_value.setter
    def d2_value(self, val: int | None) -> None:
        self.value = val


class TraceLogTailer(_TraceLogTailer):
    """Managed incremental reader for a growing TriCore QEMU `-d cpu` trace file."""

    def __init__(
        self,
        log_path: str,
        target_pc: int,
        max_bytes: int = MAX_TRACE_LOG_BYTES,
        chunk_size: int = TRACE_READ_CHUNK_BYTES,
    ) -> None:
        super().__init__(
            log_path=log_path,
            parser=TraceStreamParser(target_pc),
            max_bytes=max_bytes,
            chunk_size=chunk_size,
        )


def parse_d2_at_pc(log: str, target_pc: int) -> int | None:
    parser = TraceStreamParser(target_pc)
    return parser.feed(log)


def find_qemu_rh850() -> str | None:
    """Locate qemu-system-rh850 via env overrides, PATH, or ~/bin/qemu-system-rh850."""
    for env_key in ("QEMU_RH850", "RUSTAUTO_QEMU_RH850_BIN"):
        val = os.environ.get(env_key, "").strip()
        if val and os.path.isfile(val) and os.access(val, os.X_OK):
            return val
    found = shutil.which("qemu-system-rh850")
    if found:
        return found
    home_bin = Path.home() / "bin" / "qemu-system-rh850"
    if home_bin.is_file() and os.access(home_bin, os.X_OK):
        return str(home_bin)
    return None


class Rh850TraceStreamParser(_TraceStreamParser):
    """Stateful streaming line parser for QEMU `-d cpu` RH850 trace logs."""

    def __init__(self, target_pc: int) -> None:
        super().__init__(
            pc_marker="pc=",
            pc_prefix=f"pc=0x{target_pc:08x}",
            extract_value=_extract_rh850_r10,
        )

    @property
    def r10_value(self) -> int | None:
        return self.value

    @r10_value.setter
    def r10_value(self, val: int | None) -> None:
        self.value = val


class Rh850TraceLogTailer(_TraceLogTailer):
    """Managed incremental reader for a growing RH850 QEMU `-d cpu` trace file."""

    def __init__(
        self,
        log_path: str,
        target_pc: int,
        max_bytes: int = MAX_TRACE_LOG_BYTES,
        chunk_size: int = TRACE_READ_CHUNK_BYTES,
    ) -> None:
        super().__init__(
            log_path=log_path,
            parser=Rh850TraceStreamParser(target_pc),
            max_bytes=max_bytes,
            chunk_size=chunk_size,
        )


def parse_r10_at_pc(log: str, target_pc: int) -> int | None:
    parser = Rh850TraceStreamParser(target_pc)
    return parser.feed(log)


def _run_qemu(
    *,
    qemu_bin: str,
    machine: str,
    cpu: str,
    elf_path: str,
    halt_pc: int,
    tailer_cls: type[TraceLogTailer] | type[Rh850TraceLogTailer],
    timeout_s: float,
    log_prefix: str,
    timeout_label: str,
) -> int:
    with tempfile.NamedTemporaryFile(prefix=log_prefix, suffix=".log", delete=False) as tf:
        log_path = tf.name
    proc = None
    try:
        proc = subprocess.Popen(
            [
                qemu_bin,
                "-M",
                machine,
                "-cpu",
                cpu,
                "-nographic",
                "-monitor",
                "none",
                "-serial",
                "none",
                "-d",
                "cpu",
                "-D",
                log_path,
                "-kernel",
                elf_path,
            ],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        with tailer_cls(log_path, halt_pc, max_bytes=MAX_TRACE_LOG_BYTES) as tailer:
            t0 = time.monotonic()
            val = None
            while time.monotonic() - t0 < timeout_s:
                val = tailer.drain()
                if val is not None or tailer.bytes_read >= MAX_TRACE_LOG_BYTES:
                    break
                if proc.poll() is not None:
                    val = tailer.drain()
                    break
                time.sleep(0.02)
            if proc.poll() is None:
                proc.kill()
            proc.wait()
            if val is None:
                val = tailer.drain()
        if val is None:
            raise RuntimeError(f"{timeout_label} timeout waiting for PC=0x{halt_pc:08x} on {elf_path}")
        return val
    finally:
        if proc is not None and proc.poll() is None:
            proc.kill()
            proc.wait()
        if os.path.exists(log_path):
            os.unlink(log_path)


def run_qemu_rh850(
    elf_path: str,
    halt_pc: int,
    timeout_s: float = 10.0,
    machine: str = "rh850-u2b",
    cpu: str = "g4mh2",
    qemu_bin: str | None = None,
) -> int:
    exe = qemu_bin or find_qemu_rh850()
    if not exe:
        raise RuntimeError("qemu-system-rh850 not found (set QEMU_RH850 or install in ~/bin)")
    return _run_qemu(
        qemu_bin=exe,
        machine=machine,
        cpu=cpu,
        elf_path=elf_path,
        halt_pc=halt_pc,
        tailer_cls=Rh850TraceLogTailer,
        timeout_s=timeout_s,
        log_prefix="rustauto-rh850-",
        timeout_label="RH850 QEMU",
    )


def run_qemu_tricore(
    elf_path: str,
    halt_pc: int,
    timeout_s: float = 10.0,
    *,
    machine: str = "tricore_testboard",
    cpu: str = "tc37x",
    qemu_bin: str = "qemu-system-tricore",
) -> int:
    return _run_qemu(
        qemu_bin=qemu_bin,
        machine=machine,
        cpu=cpu,
        elf_path=elf_path,
        halt_pc=halt_pc,
        tailer_cls=TraceLogTailer,
        timeout_s=timeout_s,
        log_prefix="rustauto-cdiff-",
        timeout_label="QEMU",
    )
