#!/usr/bin/env python3
"""Offline unit tests for bounded ThreadPoolExecutor concurrency in standalone C and QEMU scripts."""

from __future__ import annotations

import contextlib
import importlib
import importlib.util
import io
import os
from pathlib import Path
import subprocess
import sys
import threading
import time
import types
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS_DIR = ROOT / "scripts"


def _load_script(filename: str, module_name: str):
    if str(SCRIPTS_DIR) not in sys.path:
        sys.path.insert(0, str(SCRIPTS_DIR))
    spec = importlib.util.spec_from_file_location(module_name, str(SCRIPTS_DIR / filename))
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


run_qemu_check = _load_script("run-qemu-check.py", "test_run_qemu_check_mod")
test_standalone_c = _load_script("test-standalone-c.py", "test_standalone_c_mod")
cli_util = importlib.import_module("cli_util")


class TestJobsCliParsing(unittest.TestCase):
    def test_default_jobs_is_bounded_by_eight(self) -> None:
        with mock.patch("os.cpu_count", return_value=None):
            self.assertEqual(cli_util.default_jobs(), 4)
        with mock.patch("os.cpu_count", return_value=2):
            self.assertEqual(cli_util.default_jobs(), 2)
        with mock.patch("os.cpu_count", return_value=4):
            self.assertEqual(cli_util.default_jobs(), 4)
        with mock.patch("os.cpu_count", return_value=16):
            self.assertEqual(cli_util.default_jobs(), 8)

    def test_invalid_jobs_rejected_by_both_scripts(self) -> None:
        scripts = [
            ("test-standalone-c.py", [sys.executable, str(SCRIPTS_DIR / "test-standalone-c.py")]),
            (
                "run-qemu-check.py",
                [sys.executable, str(SCRIPTS_DIR / "run-qemu-check.py"), "a.elf=1:A"],
            ),
        ]
        bad_args = [
            ["--jobs", "0"],
            ["-j", "0"],
            ["--jobs", "-1"],
            ["-j", "-4"],
            ["--jobs", "abc"],
        ]
        for name, base_cmd in scripts:
            for extra in bad_args:
                with self.subTest(script=name, args=extra):
                    proc = subprocess.run(
                        [*base_cmd, *extra],
                        cwd=ROOT,
                        text=True,
                        capture_output=True,
                        check=False,
                    )
                    self.assertNotEqual(proc.returncode, 0)
                    self.assertNotIn("Traceback", proc.stderr)
                    self.assertIn("usage:", proc.stderr.lower())

    def test_help_documents_jobs_flag(self) -> None:
        for script in ("test-standalone-c.py", "run-qemu-check.py"):
            proc = subprocess.run(
                [sys.executable, str(SCRIPTS_DIR / script), "--help"],
                cwd=ROOT,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            self.assertIn("--jobs", proc.stdout)
            self.assertIn("-j", proc.stdout)


class TestRunQemuCheckConcurrency(unittest.TestCase):
    def _invoke(
        self,
        argv: list[str],
        runner: types.SimpleNamespace,
    ) -> tuple[int, str, str]:
        stdout = io.StringIO()
        stderr = io.StringIO()
        with (
            mock.patch.object(cli_util, "require_tools", return_value=None),
            mock.patch.object(run_qemu_check, "_load_qemu_runner", return_value=runner),
            contextlib.redirect_stdout(stdout),
            contextlib.redirect_stderr(stderr),
        ):
            rc = run_qemu_check.main(argv)
        return rc, stdout.getvalue(), stderr.getvalue()

    def test_multi_spec_runs_concurrently_and_preserves_input_order(self) -> None:
        barrier = threading.Barrier(3, timeout=2.0)
        delays = {"a.elf": 0.06, "b.elf": 0.03, "c.elf": 0.0}
        values = {"a.elf": 11, "b.elf": 22, "c.elf": 33}

        def fake_find_symbol(elf: str, _sym: str) -> int:
            return 0x80000000 + values[elf]

        def fake_run_qemu(elf: str, _pc: int) -> int:
            # Fails with BrokenBarrierError if specs do not execute concurrently.
            barrier.wait()
            time.sleep(delays[elf])
            return values[elf]

        runner = types.SimpleNamespace(
            find_symbol=fake_find_symbol,
            run_qemu_tricore=fake_run_qemu,
        )
        specs = ["a.elf=11:First", "b.elf=22:Second", "c.elf=33:Third"]
        rc, out, err = self._invoke(["--jobs", "3", *specs], runner)
        self.assertEqual(rc, 0, msg=err)
        self.assertEqual(err, "")
        self.assertEqual(
            out.splitlines(),
            [
                "First QEMU tc37x PASS: d2=11 == expected=11",
                "Second QEMU tc37x PASS: d2=22 == expected=22",
                "Third QEMU tc37x PASS: d2=33 == expected=33",
            ],
        )

    def test_jobs_one_runs_strictly_serially(self) -> None:
        lock = threading.Lock()
        active = 0
        peak = 0

        def fake_run_qemu(_elf: str, _pc: int) -> int:
            nonlocal active, peak
            with lock:
                active += 1
                peak = max(peak, active)
            time.sleep(0.02)
            with lock:
                active -= 1
            return 7

        runner = types.SimpleNamespace(
            find_symbol=lambda _elf, _sym: 0x80000000,
            run_qemu_tricore=fake_run_qemu,
        )
        rc, out, err = self._invoke(
            ["--jobs", "1", "a.elf=7:A", "b.elf=7:B", "c.elf=7:C"],
            runner,
        )
        self.assertEqual(rc, 0, msg=err)
        self.assertEqual(peak, 1)
        self.assertEqual(len(out.splitlines()), 3)

    def test_failure_propagation_matches_serial_order_for_mismatch_and_error(self) -> None:
        delays = {"a.elf": 0.05, "b.elf": 0.03, "c.elf": 0.0}
        got_vals = {"a.elf": 10, "b.elf": 99, "c.elf": 88}

        def fake_run_qemu(elf: str, _pc: int) -> int:
            time.sleep(delays[elf])
            return got_vals[elf]

        runner = types.SimpleNamespace(
            find_symbol=lambda _elf, _sym: 0x80000000,
            run_qemu_tricore=fake_run_qemu,
        )
        specs = ["a.elf=10:A", "b.elf=20:B", "c.elf=30:C"]
        rc_serial, out_serial, err_serial = self._invoke(["--jobs", "1", *specs], runner)
        rc_par, out_par, err_par = self._invoke(["--jobs", "3", *specs], runner)

        self.assertEqual(rc_serial, 1)
        self.assertEqual(rc_par, rc_serial)
        self.assertEqual(out_par, out_serial)
        self.assertEqual(err_par, err_serial)
        self.assertEqual(out_par.splitlines(), ["A QEMU tc37x PASS: d2=10 == expected=10"])
        self.assertEqual(
            err_par.splitlines(),
            ["ERROR: B mismatch: tc37x d2=99 != expected=20"],
        )

        # Exception case: RuntimeError on B while C fails faster.
        def fake_run_qemu_exc(elf: str, _pc: int) -> int:
            time.sleep(delays[elf])
            if elf == "b.elf":
                raise RuntimeError("QEMU timeout on b.elf")
            if elf == "c.elf":
                raise RuntimeError("QEMU timeout on c.elf")
            return 10

        runner_exc = types.SimpleNamespace(
            find_symbol=lambda _elf, _sym: 0x80000000,
            run_qemu_tricore=fake_run_qemu_exc,
        )
        rc_s2, out_s2, err_s2 = self._invoke(["--jobs", "1", *specs], runner_exc)
        rc_p2, out_p2, err_p2 = self._invoke(["--jobs", "3", *specs], runner_exc)
        self.assertEqual(rc_s2, 1)
        self.assertEqual(rc_p2, rc_s2)
        self.assertEqual(out_p2, out_s2)
        self.assertEqual(err_p2, err_s2)
        self.assertIn("ERROR: B: QEMU timeout on b.elf", err_p2)

    def test_concurrent_mock_qemu_subprocesses_isolated_and_reaped(self) -> None:
        import stat
        import tempfile

        with tempfile.TemporaryDirectory(prefix="rustauto-par-qemu-") as td:
            mock_qemu = Path(td) / "qemu-system-tricore"
            pid_file = Path(td) / "pids.log"
            mock_qemu.write_text(
                f"#!{sys.executable}\n"
                "import os, sys, time\n"
                "args = sys.argv[1:]\n"
                "log_path = args[args.index('-D') + 1]\n"
                "elf_path = args[args.index('-kernel') + 1]\n"
                f"with open({str(pid_file)!r}, 'a', encoding='utf-8') as pf:\n"
                "    pf.write(f'{os.getpid()}\\n')\n"
                "val = {'a.elf': '0000000a', 'b.elf': '00000014', 'c.elf': '0000001e'}[os.path.basename(elf_path)]\n"
                "delay = {'a.elf': 0.08, 'b.elf': 0.04, 'c.elf': 0.01}[os.path.basename(elf_path)]\n"
                "time.sleep(delay)\n"
                "with open(log_path, 'w', encoding='ascii') as f:\n"
                "    f.write('PC: 80000004 PSW: 00000b80 ICR: 00000000\\n')\n"
                "    f.write(f'GPR D00: 00000000 00000000 {val} 00000000\\n')\n"
                "    f.flush()\n"
                "    time.sleep(2.0)\n",
                encoding="utf-8",
            )
            mock_qemu.chmod(mock_qemu.stat().st_mode | stat.S_IXUSR)

            elves = []
            for name in ("a.elf", "b.elf", "c.elf"):
                p = Path(td) / name
                p.write_bytes(b"\x7fELF")
                elves.append(str(p))

            cdiff = run_qemu_check._load_qemu_runner()
            old_path = os.environ.get("PATH", "")
            os.environ["PATH"] = f"{td}:{old_path}"
            stdout = io.StringIO()
            stderr = io.StringIO()
            try:
                with (
                    mock.patch.object(cdiff, "find_symbol", return_value=0x80000004),
                    mock.patch.object(run_qemu_check, "_load_qemu_runner", return_value=cdiff),
                    contextlib.redirect_stdout(stdout),
                    contextlib.redirect_stderr(stderr),
                ):
                    rc = run_qemu_check.main(
                        [
                            "--jobs",
                            "3",
                            f"{elves[0]}=10:A",
                            f"{elves[1]}=99:B",  # intentional mismatch
                            f"{elves[2]}=30:C",
                        ]
                    )
            finally:
                os.environ["PATH"] = old_path

            self.assertEqual(rc, 1)
            self.assertEqual(stdout.getvalue().splitlines(), ["A QEMU tc37x PASS: d2=10 == expected=10"])
            self.assertEqual(
                stderr.getvalue().splitlines(),
                ["ERROR: B mismatch: tc37x d2=20 != expected=99"],
            )
            # Confirm every spawned mock qemu-system-tricore process has already exited (no orphans).
            pids = [int(line) for line in pid_file.read_text(encoding="utf-8").splitlines() if line.strip()]
            self.assertGreaterEqual(len(pids), 2)
            for pid in pids:
                with self.assertRaises(ProcessLookupError):
                    os.kill(pid, 0)


class TestStandaloneCConcurrency(unittest.TestCase):
    def _make_fake_subprocess(
        self,
        *,
        fail_match: str | None = None,
        bad_eflags_elf: str | None = None,
        missing_eh_elf: str | None = None,
        bad_runtime_archive: str | None = None,
        bad_atomic_archive: str | None = None,
        qemu_rc: int = 0,
        track_concurrency: bool = False,
    ):
        lock = threading.Lock()
        active_by_phase: dict[str, int] = {}
        peak_by_phase: dict[str, int] = {}
        qemu_cmds: list[list[str]] = []
        completed_before_qemu: list[str] = []

        eflags_by_elf = {
            f"build/clang-standalone/{name}": eflags
            for name, _tool, _flags, _src, eflags, _eh in test_standalone_c.CROSS_CASES
        }
        host_idx = {
            cmd[-1]: idx for idx, cmd in enumerate(test_standalone_c.HOST_BUILDS)
        }
        cross_idx = {
            f"build/clang-standalone/{case[0]}": idx
            for idx, case in enumerate(test_standalone_c.CROSS_CASES)
        }

        def _classify(cmd: list[str]) -> str:
            if len(cmd) >= 2 and cmd[1] == "scripts/run-qemu-check.py":
                return "qemu"
            if cmd[0] in ("cc", "c++"):
                return "host"
            if cmd[0].endswith(("clang", "clang++")) or cmd[0] == "readelf" or "dwarfdump" in cmd[0]:
                return "cross"
            if "objdump" in cmd[0]:
                return "runtime"
            if "nm" in cmd[0]:
                return "atomic"
            return "other"

        def fake_run(cmd: list[str], **_kwargs) -> subprocess.CompletedProcess[str]:
            phase = _classify(cmd)
            if phase == "qemu":
                with lock:
                    qemu_cmds.append(list(cmd))
                return subprocess.CompletedProcess(cmd, qemu_rc, "", "")

            if track_concurrency:
                with lock:
                    cur = active_by_phase.get(phase, 0) + 1
                    active_by_phase[phase] = cur
                    peak_by_phase[phase] = max(peak_by_phase.get(phase, 0), cur)

            try:
                # Reverse delays within phases to stress deterministic output ordering.
                if track_concurrency:
                    if phase == "host":
                        idx = host_idx.get(cmd[-1], 0)
                        time.sleep(0.008 * (len(test_standalone_c.HOST_BUILDS) - idx))
                    elif phase == "cross" and cmd[0].endswith(("clang", "clang++")):
                        idx = cross_idx.get(cmd[-1], 0)
                        time.sleep(0.0015 * (len(test_standalone_c.CROSS_CASES) - idx))
                    elif phase in ("runtime", "atomic"):
                        time.sleep(0.01)
                elif phase == "cross" and cmd[0].endswith(("clang", "clang++")):
                    idx = cross_idx.get(cmd[-1], 0)
                    time.sleep(0.0005 * (len(test_standalone_c.CROSS_CASES) - idx))

                if fail_match and any(fail_match in tok for tok in cmd):
                    return subprocess.CompletedProcess(cmd, 2, "", f"compile error on {fail_match}\n")

                if phase == "host":
                    with lock:
                        completed_before_qemu.append(cmd[-1])
                    return subprocess.CompletedProcess(cmd, 0, f"[host-ok] {cmd[-1]}\n", "")

                if cmd[0].endswith(("clang", "clang++")):
                    with lock:
                        completed_before_qemu.append(cmd[-1])
                    return subprocess.CompletedProcess(cmd, 0, "", "")

                if cmd[:2] == ["readelf", "-h"]:
                    elf = cmd[2]
                    ef = "0x000000" if elf == bad_eflags_elf else eflags_by_elf[elf]
                    return subprocess.CompletedProcess(cmd, 0, f"Flags: {ef}\n", "")

                if cmd[:2] == ["readelf", "-S"]:
                    elf = cmd[2]
                    if elf == missing_eh_elf:
                        return subprocess.CompletedProcess(cmd, 0, ".eh_frame .eh_frame_hdr\n", "")
                    return subprocess.CompletedProcess(
                        cmd, 0, ".eh_frame .eh_frame_hdr .gcc_except_table\n", ""
                    )

                if "dwarfdump" in cmd[0]:
                    elf = cmd[-1]
                    return subprocess.CompletedProcess(cmd, 0, f"Verifying {elf}: No errors.\n", "")

                if "objdump" in cmd[0]:
                    archive = cmd[-1]
                    if bad_runtime_archive and archive.endswith(bad_runtime_archive):
                        return subprocess.CompletedProcess(cmd, 0, "nop\n", "")
                    return subprocess.CompletedProcess(cmd, 0, "add.df\nswap.w\nldl.w\n", "")

                if "nm" in cmd[0]:
                    archive = cmd[-1]
                    if bad_atomic_archive and archive.endswith(bad_atomic_archive):
                        return subprocess.CompletedProcess(cmd, 0, "U __atomic_load_4\n", "")
                    return subprocess.CompletedProcess(cmd, 0, "U memcpy\n", "")

                return subprocess.CompletedProcess(cmd, 0, "", "")
            finally:
                if track_concurrency:
                    with lock:
                        active_by_phase[phase] -= 1

        return fake_run, peak_by_phase, qemu_cmds, completed_before_qemu

    def _invoke(self, argv: list[str], fake_run) -> tuple[int, str, str]:
        stdout = io.StringIO()
        stderr = io.StringIO()
        with (
            mock.patch.object(cli_util, "require_tools", return_value=None),
            mock.patch.object(cli_util, "resolve_dwarfdump", return_value="llvm-dwarfdump"),
            mock.patch.object(test_standalone_c.subprocess, "run", side_effect=fake_run),
            mock.patch.dict(
                os.environ,
                {
                    "TOOLCHAIN_BIN": "build/toolchain/bin",
                    "LLVM_OBJDUMP": "llvm-objdump",
                    "LLVM_NM": "llvm-nm",
                    "HOST_CC": "cc",
                    "HOST_CXX": "c++",
                },
                clear=False,
            ),
            contextlib.redirect_stdout(stdout),
            contextlib.redirect_stderr(stderr),
        ):
            rc = test_standalone_c.main(argv)
        return rc, stdout.getvalue(), stderr.getvalue()

    def test_parallel_matches_serial_output_and_forwards_jobs(self) -> None:
        fake_serial, peak_serial, qemu_serial, _ = self._make_fake_subprocess(track_concurrency=True)
        fake_par, peak_par, qemu_par, completed_par = self._make_fake_subprocess(track_concurrency=True)

        rc_s, out_s, err_s = self._invoke(["--jobs", "1"], fake_serial)
        rc_p, out_p, err_p = self._invoke(["--jobs", "4"], fake_par)

        self.assertEqual(rc_s, 0, msg=err_s)
        self.assertEqual(rc_p, 0, msg=err_p)
        self.assertEqual(out_p, out_s)
        self.assertEqual(err_p, err_s)

        # Verify serial stayed at concurrency 1 and parallel ran >1 concurrently in every phase.
        for phase in ("host", "cross", "runtime", "atomic"):
            self.assertEqual(peak_serial[phase], 1, msg=f"serial phase {phase} ran concurrently")
            self.assertGreater(peak_par[phase], 1, msg=f"parallel phase {phase} did not run concurrently")

        # Verify --jobs forwarding to trailing scripts/run-qemu-check.py after all 25 builds finish.
        self.assertEqual(len(qemu_serial), 1)
        self.assertEqual(len(qemu_par), 1)
        self.assertEqual(qemu_serial[0][1:4], ["scripts/run-qemu-check.py", "--jobs", "1"])
        self.assertEqual(qemu_par[0][1:4], ["scripts/run-qemu-check.py", "--jobs", "4"])
        self.assertEqual(len(completed_par), len(test_standalone_c.HOST_BUILDS) + len(test_standalone_c.CROSS_CASES))

    def test_failure_diagnostics_identical_between_serial_and_parallel(self) -> None:
        scenarios = [
            ("host_fail", {"fail_match": "standalone_cpp_app.cpp"}, "compile error on standalone_cpp_app.cpp"),
            ("bad_eflags", {"bad_eflags_elf": "build/clang-standalone/c_tc49.elf"}, "ERROR: expected 0x80000 in build/clang-standalone/c_tc49.elf"),
            ("missing_eh", {"missing_eh_elf": "build/clang-standalone/cpp_exc_tc37.elf"}, "ERROR: missing section .gcc_except_table in build/clang-standalone/cpp_exc_tc37.elf"),
            ("bad_runtime", {"bad_runtime_archive": "tricore/tc162/lib/libc.a"}, "ERROR: missing /swap\\.w/ in"),
            ("bad_atomic", {"bad_atomic_archive": "rh850/g3m/lib/libc.a"}, "ERROR: unexpected unresolved __atomic_ symbol in"),
            ("qemu_fail", {"qemu_rc": 1}, ""),
        ]
        for label, kwargs, expected_err in scenarios:
            with self.subTest(scenario=label):
                fake_s, _, _, _ = self._make_fake_subprocess(**kwargs)
                fake_p, _, _, _ = self._make_fake_subprocess(**kwargs)
                rc_s, out_s, err_s = self._invoke(["--jobs", "1"], fake_s)
                rc_p, out_p, err_p = self._invoke(["--jobs", "4"], fake_p)
                self.assertNotEqual(rc_s, 0)
                self.assertEqual(rc_p, rc_s)
                self.assertEqual(out_p, out_s)
                self.assertEqual(err_p, err_s)
                if expected_err:
                    self.assertIn(expected_err, err_p)


if __name__ == "__main__":
    unittest.main()
