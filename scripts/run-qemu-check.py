#!/usr/bin/env python3
"""Run one or more TriCore ELF32 binaries on QEMU tc37x and assert halt d2 values.

Usage:
  scripts/run-qemu-check.py [--symbol _halt] [-j N] SPEC [SPEC ...]

Each SPEC has the form:
  ELF=EXPECTED[:LABEL]

EXPECTED is either:
  - an integer literal (decimal or 0x... hex)
  - @exit:HOST_BIN  (runs HOST_BIN and uses its process exit code)
  - @HOST_BIN       (runs HOST_BIN and parses its decimal/hex stdout)
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import importlib.util
from pathlib import Path
import subprocess
import sys

import cli_util

ROOT = Path(__file__).resolve().parent.parent


class _SpecResult:
    __slots__ = ("ok", "stdout", "stderr", "exit_code")

    def __init__(self, ok: bool, stdout: str = "", stderr: str = "", exit_code: int = 0) -> None:
        self.ok = ok
        self.stdout = stdout
        self.stderr = stderr
        self.exit_code = exit_code


def _load_qemu_runner():
    path = ROOT / "scripts" / "c-differential-qemu.py"
    spec = importlib.util.spec_from_file_location("c_differential_qemu", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Failed to load {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _split_spec(spec: str) -> tuple[str, str, str]:
    if "=" not in spec:
        raise ValueError(f"Invalid spec '{spec}' (expected ELF=EXPECTED[:LABEL])")
    elf, rhs = spec.split("=", 1)
    if not elf:
        raise ValueError(f"Invalid spec '{spec}': missing ELF path (expected ELF=EXPECTED[:LABEL])")
    # Split optional :LABEL from the right, ignoring ':' in '@exit:PATH'.
    if rhs.startswith("@exit:"):
        rest = rhs[len("@exit:") :]
        if ":" in rest:
            bin_path, label = rest.rsplit(":", 1)
            expected_raw = f"@exit:{bin_path}"
        else:
            bin_path = rest
            expected_raw, label = rhs, elf
        if not bin_path:
            raise ValueError(f"Invalid spec '{spec}': missing host binary after '@exit:'")
    elif rhs.startswith("@"):
        if ":" in rhs:
            expected_raw, label = rhs.rsplit(":", 1)
        else:
            expected_raw, label = rhs, elf
        if len(expected_raw) <= 1:
            raise ValueError(f"Invalid spec '{spec}': missing host binary after '@'")
    elif ":" in rhs:
        expected_raw, label = rhs.rsplit(":", 1)
    else:
        expected_raw, label = rhs, elf

    if not expected_raw:
        raise ValueError(f"Invalid spec '{spec}': missing EXPECTED value (expected ELF=EXPECTED[:LABEL])")
    if not expected_raw.startswith("@"):
        try:
            int(expected_raw, 0)
        except ValueError as exc:
            raise ValueError(
                f"Invalid spec '{spec}': EXPECTED '{expected_raw}' is not an integer or @HOST_BIN"
            ) from exc
    return elf, expected_raw, label


def _resolve_expected(raw: str) -> int:
    if raw.startswith("@exit:"):
        bin_path = raw[len("@exit:") :]
        proc = subprocess.run([bin_path], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        return proc.returncode
    if raw.startswith("@"):
        bin_path = raw[1:]
        out = subprocess.check_output([bin_path], text=True).strip()
        return int(out, 0)
    return int(raw, 0)


def _run_single_spec(
    runner,
    elf: str,
    expected_raw: str,
    label: str,
    symbol: str,
) -> _SpecResult:
    try:
        expected = _resolve_expected(expected_raw)
        pc = runner.find_symbol(elf, symbol)
        got = runner.run_qemu_tricore(elf, pc)
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as exc:
        return _SpecResult(ok=False, stderr=f"ERROR: {label}: {exc}\n", exit_code=1)
    if got != expected:
        return _SpecResult(
            ok=False,
            stderr=f"ERROR: {label} mismatch: tc37x d2={got} != expected={expected}\n",
            exit_code=1,
        )
    return _SpecResult(
        ok=True,
        stdout=f"{label} QEMU tc37x PASS: d2={got} == expected={expected}\n",
        exit_code=0,
    )


def _emit_result(res: _SpecResult) -> None:
    if res.stdout:
        sys.stdout.write(res.stdout)
    if res.stderr:
        sys.stderr.write(res.stderr)


def main(argv: list[str] | None = None) -> int:
    default_jobs = cli_util.default_jobs()
    parser = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument("--symbol", default="_halt", help="Halt symbol name (default: _halt)")
    parser.add_argument(
        "-j",
        "--jobs",
        type=cli_util.positive_int,
        default=default_jobs,
        help=f"Maximum concurrent QEMU worker threads (default: {default_jobs})",
    )
    parser.add_argument("specs", nargs="+", metavar="ELF=EXPECTED[:LABEL]")
    args = parser.parse_args(argv)

    parsed_specs: list[tuple[str, str, str]] = []
    for raw in args.specs:
        try:
            parsed_specs.append(_split_spec(raw))
        except ValueError as exc:
            parser.error(str(exc))

    cli_util.require_tools(
        [
            cli_util.ToolSpec(
                "qemu-system-tricore",
                "qemu-system-tricore",
                "Install qemu-system-misc (e.g. 'sudo apt-get install qemu-system-misc').",
            ),
        ],
        root=ROOT,
    )

    runner = _load_qemu_runner()
    if len(parsed_specs) == 1 or args.jobs == 1:
        for elf, expected_raw, label in parsed_specs:
            res = _run_single_spec(runner, elf, expected_raw, label, args.symbol)
            _emit_result(res)
            if not res.ok:
                return res.exit_code
        return 0

    workers = min(args.jobs, len(parsed_specs))
    with ThreadPoolExecutor(max_workers=workers) as pool:
        futures = [
            pool.submit(_run_single_spec, runner, elf, expected_raw, label, args.symbol)
            for elf, expected_raw, label in parsed_specs
        ]
        for idx, fut in enumerate(futures):
            res = fut.result()
            _emit_result(res)
            if not res.ok:
                for pending in futures[idx + 1 :]:
                    pending.cancel()
                return res.exit_code
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
