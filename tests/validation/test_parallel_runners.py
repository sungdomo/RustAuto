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
    sys.modules[module_name] = mod
    spec.loader.exec_module(mod)
    return mod


run_qemu_check = _load_script("run-qemu-check.py", "test_run_qemu_check_mod")
test_standalone_c = _load_script("test-standalone-c.py", "test_standalone_c_mod")
test_cmake_staticlib = _load_script("test-cmake-staticlib.py", "test_cmake_staticlib_mod")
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


test_abi_torture = _load_script("test-abi-torture.py", "test_abi_torture_mod")
test_core_alloc = _load_script("test-core-alloc.py", "test_core_alloc_mod")
audit_target_libs = _load_script("audit-target-libs.py", "test_audit_target_libs_mod")
test_fls_validation = _load_script("test-fls-validation.py", "test_fls_validation_mod")
test_qual_negative = _load_script("test-qualification-negative.py", "test_qual_negative_mod")


class TestQualificationParallelRunners(unittest.TestCase):
    QUAL_SCRIPTS = (
        "test-qualification-negative.py",
        "test-fls-validation.py",
        "test-abi-torture.py",
        "test-core-alloc.py",
        "audit-target-libs.py",
    )

    def test_qualification_runners_accept_and_validate_jobs_cli(self) -> None:
        bad_args = (["--jobs", "0"], ["-j", "0"], ["--jobs", "-2"], ["--jobs", "abc"])
        for script in self.QUAL_SCRIPTS:
            help_proc = subprocess.run(
                [sys.executable, str(SCRIPTS_DIR / script), "--help"],
                cwd=ROOT,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(help_proc.returncode, 0, msg=help_proc.stderr)
            self.assertIn("--jobs", help_proc.stdout)
            self.assertIn("-j", help_proc.stdout)
            for extra in bad_args:
                with self.subTest(script=script, args=extra):
                    proc = subprocess.run(
                        [sys.executable, str(SCRIPTS_DIR / script), *extra],
                        cwd=ROOT,
                        text=True,
                        capture_output=True,
                        check=False,
                    )
                    self.assertNotEqual(proc.returncode, 0)
                    self.assertNotIn("Traceback", proc.stderr)
                    self.assertIn("usage:", proc.stderr.lower())

    def test_ci_workflow_and_makefile_qual_jobs_wiring(self) -> None:
        ci_text = (ROOT / ".github" / "workflows" / "rustauto-ci.yml").read_text(encoding="utf-8")
        qual_idx = ci_text.index("Run ISO 26262-8 Qualification Suites")
        trace_idx = ci_text.index("scripts/verify-traceability.py", qual_idx)
        qual_block = ci_text[qual_idx:trace_idx]
        self.assertIn('make -j"$(nproc)"', qual_block)
        self.assertIn("QUAL_JOBS=", qual_block)
        for target in (
            "test-qual-negative",
            "test-fls-validation",
            "test-clause12-audit",
            "test-compiletest",
            "test-core-alloc",
            "test-abi-torture",
            "test-rust-fuzz",
            "test-qkit",
        ):
            self.assertIn(target, qual_block)

        mk_text = (ROOT / "mk" / "test-rust.mk").read_text(encoding="utf-8")
        self.assertIn("python3 scripts/test-qualification-negative.py $(QUAL_JOBS_FLAG)", mk_text)
        self.assertIn("python3 scripts/test-fls-validation.py $(QUAL_JOBS_FLAG)", mk_text)
        self.assertIn("python3 scripts/audit-target-libs.py $(QUAL_JOBS_FLAG)", mk_text)
        self.assertIn("python3 scripts/run-compiletest.py $(QUAL_JOBS_FLAG)", mk_text)
        self.assertIn("python3 scripts/test-core-alloc.py $(QUAL_JOBS_FLAG)", mk_text)
        self.assertIn("python3 scripts/test-abi-torture.py $(QUAL_JOBS_FLAG)", mk_text)
        self.assertIn("python3 scripts/rust-fuzz-qemu.py $(QUAL_WORKERS_FLAG)", mk_text)

    def test_abi_torture_parallel_parity_and_c_object_cache(self) -> None:
        import json
        import tempfile

        def _run_abi(jobs: int) -> tuple[int, dict, str, int, list[tuple[str, str, str]]]:
            lock = threading.Lock()
            active = 0
            peak = 0
            tc162_c_compiles: list[tuple[str, str, str]] = []

            def fake_subproc_run(cmd: list[str], **_kwargs) -> subprocess.CompletedProcess[str]:
                nonlocal active, peak
                if cmd[0].endswith("abi_host_bin"):
                    return subprocess.CompletedProcess(cmd, 0, "deadbeef\n", "")
                if cmd[0] == "host-cc" or cmd[0] == "host-rustc":
                    return subprocess.CompletedProcess(cmd, 0, "", "")
                with lock:
                    active += 1
                    peak = max(peak, active)
                try:
                    time.sleep(0.015)
                    if cmd[0] == "/mock/clang":
                        triple = next(a.split("=", 1)[1] for a in cmd if a.startswith("--target="))
                        cpu = next(a.split("=", 1)[1] for a in cmd if a.startswith("-mcpu="))
                        opt = next(a for a in cmd if a.startswith("-O"))
                        if cpu == "tc37x":
                            with lock:
                                tc162_c_compiles.append((triple, cpu, opt))
                        out_path = Path(cmd[cmd.index("-o") + 1])
                        out_path.write_bytes(b"\x7fELF")
                    elif cmd[0] == "/mock/rustc":
                        out_path = Path(cmd[cmd.index("-o") + 1])
                        out_path.write_bytes(b"\x7fELF")
                    return subprocess.CompletedProcess(cmd, 0, "", "")
                finally:
                    with lock:
                        active -= 1

            with tempfile.TemporaryDirectory(prefix="rustauto-abi-unit-") as td:
                tdir = Path(td)
                for name in ("tricore_start_qemu.o", "tricore_tc4xx_start_ram.o", "rh850_start.o"):
                    (tdir / name).write_bytes(b"\x7fELF")
                report_path = tdir / "abi_report.json"
                stdout = io.StringIO()
                stderr = io.StringIO()
                real_is_file = Path.is_file

                def fake_is_file(self_p: Path) -> bool:
                    if self_p.name in ("tricore_start_qemu.o", "tricore_tc4xx_start_ram.o", "rh850_start.o"):
                        return True
                    return real_is_file(self_p)

                def fake_eflags(elf_str: str) -> int:
                    return test_abi_torture.TC18_EFLAGS if "tc18" in elf_str else test_abi_torture.RH850_EFLAGS

                with (
                    mock.patch.object(
                        cli_util,
                        "find_binary",
                        side_effect=lambda name, *_a, **kw: (
                            Path("host-cc")
                            if kw.get("env_var") == "HOST_CC"
                            else Path("host-rustc")
                            if kw.get("env_var") == "RUSTC"
                            else Path(f"/mock/{name}")
                        ),
                    ),
                    mock.patch.object(cli_util, "find_sysroot", return_value=tdir),
                    mock.patch.object(test_abi_torture, "find_qemu_rh850", return_value=None),
                    mock.patch.object(test_abi_torture, "run_qemu_tricore", return_value=0xDEADBEEF),
                    mock.patch.object(cli_util, "verify_dwarf", return_value=None),
                    mock.patch.object(test_abi_torture, "find_symbol", return_value=0x80000004),
                    mock.patch.object(test_abi_torture, "read_elf32_flags", side_effect=fake_eflags),
                    mock.patch.object(cli_util, "require_tools", return_value=None),
                    mock.patch.object(cli_util, "resolve_dwarfdump", return_value="llvm-dwarfdump"),
                    mock.patch.object(Path, "is_file", fake_is_file),
                    mock.patch.object(test_abi_torture.subprocess, "run", side_effect=fake_subproc_run),
                    contextlib.redirect_stdout(stdout),
                    contextlib.redirect_stderr(stderr),
                ):
                    rc = test_abi_torture.main(["--jobs", str(jobs), "--json", str(report_path)])
                doc = json.loads(report_path.read_text(encoding="utf-8"))
                return rc, doc, stdout.getvalue(), peak, tc162_c_compiles

        rc_s, doc_s, out_s, peak_s, tc_c_s = _run_abi(1)
        rc_p, doc_p, out_p, peak_p, tc_c_p = _run_abi(4)
        self.assertEqual(rc_s, 0)
        self.assertEqual(rc_p, 0)
        self.assertEqual(doc_p, doc_s)
        self.assertEqual(out_p, out_s)
        self.assertEqual(peak_s, 1)
        self.assertGreater(peak_p, 1)
        # 5 TriCore TC1.6.2 pairs ((0,0),(2,2),(z,z),(0,2),(2,z)) -> only 3 C object compiles.
        self.assertEqual(len(tc_c_s), 3)
        self.assertEqual(len(tc_c_p), 3)

    def test_core_alloc_parallel_matches_serial(self) -> None:
        import json
        import tempfile

        def _run_core(jobs: int) -> tuple[int, dict, str, int]:
            lock = threading.Lock()
            active = 0
            peak = 0

            def fake_subproc_run(cmd: list[str], **_kwargs) -> subprocess.CompletedProcess[str]:
                nonlocal active, peak
                if cmd[0].endswith("host_core_alloc"):
                    return subprocess.CompletedProcess(cmd, 0, "[PASS] t1\nRESULT=0xA0000018\n", "")
                if cmd[0].endswith("neg_host"):
                    return subprocess.CompletedProcess(cmd, 1, "RESULT=0xE0010001\n", "")
                if cmd[0] == "host-rustc" and "neg_harness.rs" not in cmd[-3]:
                    return subprocess.CompletedProcess(cmd, 0, "", "")
                with lock:
                    active += 1
                    peak = max(peak, active)
                try:
                    time.sleep(0.015)
                    return subprocess.CompletedProcess(cmd, 0, "", "")
                finally:
                    with lock:
                        active -= 1

            def fake_qemu(elf: str, _pc: int) -> int:
                return 0xE0010001 if "neg_harness" in elf else 0xA0000018

            with tempfile.TemporaryDirectory(prefix="rustauto-core-unit-") as td:
                tdir = Path(td)
                report_path = tdir / "core_alloc.json"
                stdout = io.StringIO()
                stderr = io.StringIO()
                real_is_file = Path.is_file

                def fake_is_file(self_p: Path) -> bool:
                    if self_p.name in ("tricore_start_qemu.o", "tricore_tc4xx_start_ram.o", "rh850_start.o"):
                        return True
                    return real_is_file(self_p)

                def fake_eflags(elf_str: str) -> int:
                    return test_core_alloc.TC18_EFLAGS if "tc18" in elf_str else test_core_alloc.RH850_EFLAGS

                with (
                    mock.patch.object(cli_util, "find_rustc", return_value=Path("/mock/rustc")),
                    mock.patch.object(cli_util, "find_host_rustc", return_value="host-rustc"),
                    mock.patch.object(cli_util, "find_sysroot", return_value=tdir),
                    mock.patch.object(test_core_alloc, "find_qemu_rh850", return_value=None),
                    mock.patch.object(test_core_alloc, "run_qemu_tricore", side_effect=fake_qemu),
                    mock.patch.object(cli_util, "verify_dwarf", return_value=None),
                    mock.patch.object(test_core_alloc, "find_symbol", return_value=0x80000004),
                    mock.patch.object(test_core_alloc, "read_elf32_flags", side_effect=fake_eflags),
                    mock.patch.object(cli_util, "require_tools", return_value=None),
                    mock.patch.object(cli_util, "resolve_dwarfdump", return_value="llvm-dwarfdump"),
                    mock.patch.object(Path, "is_file", fake_is_file),
                    mock.patch.object(test_core_alloc.subprocess, "run", side_effect=fake_subproc_run),
                    contextlib.redirect_stdout(stdout),
                    contextlib.redirect_stderr(stderr),
                ):
                    rc = test_core_alloc.main(["--jobs", str(jobs), "--json", str(report_path)])
                doc = json.loads(report_path.read_text(encoding="utf-8"))
                return rc, doc, stdout.getvalue(), peak

        rc_s, doc_s, out_s, peak_s = _run_core(1)
        rc_p, doc_p, out_p, peak_p = _run_core(4)
        self.assertEqual(rc_s, 0)
        self.assertEqual(rc_p, 0)
        self.assertEqual(doc_p, doc_s)
        self.assertEqual(out_p, out_s)
        self.assertEqual(peak_s, 1)
        self.assertGreater(peak_p, 1)

    def test_audit_target_libs_parallel_matches_serial(self) -> None:
        import tempfile

        def _run_c12(jobs: int) -> tuple[int, dict, str, int]:
            lock = threading.Lock()
            active = 0
            peak = 0

            def fake_run_cmd(cmd: list[str], *, cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
                nonlocal active, peak
                if cmd[0].endswith("val_cb_host"):
                    return subprocess.CompletedProcess(cmd, 0, "424242\n", "")
                if cmd[0] == "host-rustc":
                    return subprocess.CompletedProcess(cmd, 0, "", "")
                if "--defined-only" in cmd:
                    return subprocess.CompletedProcess(cmd, 0, "00000000 T __adddf3\n", "")
                with lock:
                    active += 1
                    peak = max(peak, active)
                try:
                    time.sleep(0.015)
                    if cmd[0] == "/mock/llvm-nm":
                        if "tc162" in cmd[-1]:
                            return subprocess.CompletedProcess(cmd, 0, "00000000 T rust_main\n00000100 T __adddf3\n", "")
                        return subprocess.CompletedProcess(cmd, 0, "00000000 T rust_main\n00000100 T __udivdi3\n", "")
                    return subprocess.CompletedProcess(cmd, 0, "", "")
                finally:
                    with lock:
                        active -= 1

            with tempfile.TemporaryDirectory(prefix="rustauto-c12-unit-") as td:
                tdir = Path(td)
                json_out = tdir / "c12.json"
                md_out = tdir / "c12.md"
                with (
                    mock.patch.object(cli_util, "require_tools", return_value=None),
                    mock.patch.object(cli_util, "resolve_dwarfdump", return_value="llvm-dwarfdump"),
                    mock.patch.object(cli_util, "find_rustc", return_value=Path("/mock/rustc")),
                    mock.patch.object(
                        cli_util,
                        "find_binary",
                        side_effect=lambda name, *_a, **kw: (
                            Path("host-cc")
                            if kw.get("env_var") == "HOST_CC"
                            else Path("host-rustc")
                            if kw.get("env_var") == "RUSTC"
                            else Path(f"/mock/{name}")
                        ),
                    ),
                    mock.patch.object(cli_util, "find_sysroot", return_value=tdir),
                    mock.patch.object(audit_target_libs, "run_qemu_tricore", return_value=424242),
                    mock.patch.object(audit_target_libs, "_run_cmd", side_effect=fake_run_cmd),
                    mock.patch.object(audit_target_libs, "find_symbol", return_value=0x80000004),
                    mock.patch.object(audit_target_libs, "read_elf32_flags", return_value=audit_target_libs.TC18_EFLAGS),
                    mock.patch.dict(os.environ, {"RUSTC": "host-rustc"}, clear=False),
                ):
                    rc, report = audit_target_libs.run_audit(json_out, md_out, jobs=jobs)
                return rc, report, md_out.read_text(encoding="utf-8"), peak

        rc_s, rep_s, md_s, peak_s = _run_c12(1)
        rc_p, rep_p, md_p, peak_p = _run_c12(4)
        self.assertEqual(rc_s, 0)
        self.assertEqual(rc_p, 0)
        self.assertEqual(rep_p, rep_s)
        self.assertEqual(md_p, md_s)
        self.assertEqual(peak_s, 1)
        self.assertGreater(peak_p, 1)

    def test_fls_validation_parallel_matches_serial(self) -> None:
        import tempfile

        def _run_fls(jobs: int) -> tuple[int, dict, int]:
            lock = threading.Lock()
            active = 0
            peak = 0

            def fake_compile(**kwargs) -> subprocess.CompletedProcess[str]:
                nonlocal active, peak
                with lock:
                    active += 1
                    peak = max(peak, active)
                try:
                    time.sleep(0.015)
                    kwargs["out_elf"].write_bytes(b"\x7fELF")
                    return subprocess.CompletedProcess(["rustc"], 0, "", "")
                finally:
                    with lock:
                        active -= 1

            def fake_run_cmd(cmd: list[str], *, cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
                if cmd[0].endswith("val_fls_host"):
                    return subprocess.CompletedProcess(cmd, 0, "123456\n", "")
                if cmd[0] == "/mock/llvm-nm":
                    return subprocess.CompletedProcess(cmd, 0, "__stack_chk_guard\n__stack_chk_fail\n", "")
                return subprocess.CompletedProcess(cmd, 0, "", "")

            def fake_qemu_tc(elf: str, _pc: int, timeout_s: float = 15.0) -> int:
                if "panic_overflow" in elf:
                    return 0xDEAD_AB01
                if "panic_bounds" in elf:
                    return 0xDEAD_AB02
                if "canary" in elf:
                    return 0xCAFE_5599
                return 123456

            with tempfile.TemporaryDirectory(prefix="rustauto-fls-unit-") as td:
                tdir = Path(td)
                json_out = tdir / "fls.json"
                with (
                    mock.patch.object(cli_util, "require_tools", return_value=None),
                    mock.patch.object(cli_util, "resolve_dwarfdump", return_value="llvm-dwarfdump"),
                    mock.patch.object(cli_util, "find_rustc", return_value=Path("/mock/rustc")),
                    mock.patch.object(cli_util, "find_host_rustc", return_value="host-rustc"),
                    mock.patch.object(cli_util, "find_sysroot", return_value=tdir),
                    mock.patch.object(cli_util, "find_binary", return_value=Path("/mock/llvm-nm")),
                    mock.patch.object(test_fls_validation, "find_qemu_rh850", return_value=None),
                    mock.patch.object(test_fls_validation, "run_qemu_tricore", side_effect=fake_qemu_tc),
                    mock.patch.object(test_fls_validation, "_ensure_start_obj", side_effect=lambda p, *_a: p),
                    mock.patch.object(test_fls_validation, "_compile_tricore_elf", side_effect=fake_compile),
                    mock.patch.object(test_fls_validation, "_run_cmd", side_effect=fake_run_cmd),
                    mock.patch.object(test_fls_validation, "find_symbol", return_value=0x80000004),
                    mock.patch.object(test_fls_validation, "read_elf32_flags", return_value=test_fls_validation.TC18_EFLAGS),
                ):
                    rc, report = test_fls_validation.run_suite(
                        prefix=None, opt_levels=["0", "2", "z"], json_out=json_out, jobs=jobs
                    )
                return rc, report, peak

        rc_s, rep_s, peak_s = _run_fls(1)
        rc_p, rep_p, peak_p = _run_fls(4)
        self.assertEqual(rc_s, 0)
        self.assertEqual(rc_p, 0)
        self.assertEqual(rep_p, rep_s)
        self.assertEqual(peak_s, 1)
        self.assertGreater(peak_p, 1)

    def test_qualification_negative_parallel_matches_serial(self) -> None:
        import tempfile

        def _run_neg(jobs: int) -> tuple[list, int]:
            lock = threading.Lock()
            active = 0
            peak = 0

            def fake_run(cmd: list[str], **_kwargs) -> subprocess.CompletedProcess[str]:
                nonlocal active, peak
                with lock:
                    active += 1
                    peak = max(peak, active)
                try:
                    time.sleep(0.008)
                    return subprocess.CompletedProcess(cmd, 1, "", "rejected")
                finally:
                    with lock:
                        active -= 1

            with tempfile.TemporaryDirectory(prefix="rustauto-neg-unit-") as td:
                tdir = Path(td)
                bins = {
                    "rustauto-safety-check": tdir / "safety",
                    "rustauto-stack-analyzer": tdir / "stack",
                    "cargo-rustauto-cov": tdir / "cov",
                }
                with mock.patch.object(cli_util, "run_captured", side_effect=fake_run):
                    res = test_qual_negative.run_host_cases(bins, tdir, jobs=jobs)
                return res, peak

        res_s, peak_s = _run_neg(1)
        res_p, peak_p = _run_neg(4)
        self.assertEqual(res_p, res_s)
        self.assertEqual(peak_s, 1)
        self.assertGreater(peak_p, 1)

    def test_c_object_cache_propagates_owner_exception_to_waiters(self) -> None:
        import tempfile

        started = threading.Event()

        def failing_compile(_obj: Path, _tri: str, _cpu: str, _opt: str, _extra: tuple[str, ...]):
            started.set()
            time.sleep(0.03)
            raise RuntimeError("boom-compile-error")

        with tempfile.TemporaryDirectory(prefix="rustauto-cobj-err-") as td:
            cache = test_abi_torture.CObjectCache(Path(td), failing_compile)
            errs: list[BaseException] = []
            lock = threading.Lock()

            def worker() -> None:
                try:
                    cache.get_or_compile("tricore-unknown-none-eabi", "tc37x", "2")
                except BaseException as exc:
                    with lock:
                        errs.append(exc)

            t1 = threading.Thread(target=worker)
            t2 = threading.Thread(target=worker)
            t1.start()
            started.wait(timeout=2.0)
            t2.start()
            t1.join(timeout=2.0)
            t2.join(timeout=2.0)

            self.assertEqual(len(errs), 2)
            for exc in errs:
                self.assertIsInstance(exc, RuntimeError)
                self.assertIn("boom-compile-error", str(exc))
            # Subsequent lookup also re-raises the original error instead of KeyError.
            with self.assertRaises(RuntimeError) as ctx:
                cache.get_or_compile("tricore-unknown-none-eabi", "tc37x", "2")
            self.assertIn("boom-compile-error", str(ctx.exception))


class TestCmakeStaticlibConcurrency(unittest.TestCase):
    def test_default_jobs_bounded_by_tasks_and_cpu_count(self) -> None:
        with mock.patch("os.cpu_count", return_value=None):
            self.assertEqual(test_cmake_staticlib._default_jobs(5), 4)
        with mock.patch("os.cpu_count", return_value=2):
            self.assertEqual(test_cmake_staticlib._default_jobs(5), 2)
        with mock.patch("os.cpu_count", return_value=4):
            self.assertEqual(test_cmake_staticlib._default_jobs(5), 4)
        with mock.patch("os.cpu_count", return_value=16):
            self.assertEqual(test_cmake_staticlib._default_jobs(5), 5)

    def test_jobs_cli_and_env_precedence_and_validation(self) -> None:
        with mock.patch("os.cpu_count", return_value=4):
            with mock.patch.dict(os.environ, {}, clear=False):
                os.environ.pop("RUSTAUTO_TEST_JOBS", None)
                self.assertEqual(test_cmake_staticlib._resolve_jobs(None, 5), 4)
            with mock.patch.dict(os.environ, {"RUSTAUTO_TEST_JOBS": "2"}, clear=False):
                self.assertEqual(test_cmake_staticlib._resolve_jobs(None, 5), 2)
                self.assertEqual(test_cmake_staticlib._resolve_jobs(3, 5), 3)
            with mock.patch.dict(os.environ, {"RUSTAUTO_TEST_JOBS": "   "}, clear=False):
                self.assertEqual(test_cmake_staticlib._resolve_jobs(None, 5), 4)
            for bad in ("0", "-2", "abc"):
                with mock.patch.dict(os.environ, {"RUSTAUTO_TEST_JOBS": bad}, clear=False):
                    stderr = io.StringIO()
                    with contextlib.redirect_stderr(stderr):
                        rc = test_cmake_staticlib.main([])
                    self.assertEqual(rc, 2)
                    self.assertIn("RUSTAUTO_TEST_JOBS", stderr.getvalue())
                    self.assertNotIn("Traceback", stderr.getvalue())

        help_proc = subprocess.run(
            [sys.executable, str(SCRIPTS_DIR / "test-cmake-staticlib.py"), "--help"],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(help_proc.returncode, 0, msg=help_proc.stderr)
        self.assertIn("--jobs", help_proc.stdout)
        self.assertIn("-j", help_proc.stdout)
        self.assertIn("RUSTAUTO_TEST_JOBS", help_proc.stdout)

        for extra in (["--jobs", "0"], ["-j", "-1"], ["--jobs", "abc"]):
            proc = subprocess.run(
                [sys.executable, str(SCRIPTS_DIR / "test-cmake-staticlib.py"), *extra],
                cwd=ROOT,
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertNotEqual(proc.returncode, 0)
            self.assertNotIn("Traceback", proc.stderr)
            self.assertIn("usage:", proc.stderr.lower())

    def test_distinct_temp_roots_and_parallel_execution(self) -> None:
        seen_dirs: dict[str, Path] = {}
        seen_jobs: list[int] = []
        lock = threading.Lock()
        barrier = threading.Barrier(5, timeout=2.0)

        def record(name: str, sub: Path) -> None:
            self.assertTrue(sub.is_dir(), f"{name} temp root was not created: {sub}")
            with lock:
                seen_dirs[name] = sub
            barrier.wait()

        def fake_cpus(sub: Path, jobs: int = 1) -> None:
            with lock:
                seen_jobs.append(jobs)
            record("cpus", sub)

        stdout = io.StringIO()
        stderr = io.StringIO()
        with (
            mock.patch.object(test_cmake_staticlib, "host_triple", return_value="x86_64-unknown-linux-gnu"),
            mock.patch.object(
                test_cmake_staticlib,
                "test_real_cargo_layering_and_incremental",
                side_effect=lambda sub, _tri: record("real_cargo", sub),
            ),
            mock.patch.object(
                test_cmake_staticlib,
                "test_cpus_build_types_env_and_source_header",
                side_effect=fake_cpus,
            ),
            mock.patch.object(
                test_cmake_staticlib,
                "test_safety_check_fail_closed_and_warnings",
                side_effect=lambda sub: record("safety_fail", sub),
            ),
            mock.patch.object(
                test_cmake_staticlib,
                "test_safety_check_toggle_dedup_and_real_validator",
                side_effect=lambda sub: record("safety_toggle", sub),
            ),
            mock.patch.object(
                test_cmake_staticlib,
                "test_cargo_header_only_ffi_edit",
                side_effect=lambda sub, _tri: record("hdr_ffi", sub),
            ),
            contextlib.redirect_stdout(stdout),
            contextlib.redirect_stderr(stderr),
        ):
            rc = test_cmake_staticlib.main(["--jobs", "5"])

        self.assertEqual(rc, 0, msg=stderr.getvalue())
        self.assertEqual(stderr.getvalue(), "")
        self.assertIn("[cmake-staticlib]", stdout.getvalue())
        self.assertEqual(len(seen_dirs), 5)
        self.assertEqual(len(set(seen_dirs.values())), 5)
        self.assertNotEqual(seen_dirs["safety_fail"], seen_dirs["safety_toggle"])
        self.assertEqual(seen_jobs, [5])

    def test_jobs_one_runs_serially(self) -> None:
        lock = threading.Lock()
        active = 0
        peak = 0
        order: list[str] = []

        def run_one(name: str) -> None:
            nonlocal active, peak
            with lock:
                active += 1
                peak = max(peak, active)
                order.append(name)
            time.sleep(0.01)
            with lock:
                active -= 1

        stdout = io.StringIO()
        stderr = io.StringIO()
        with (
            mock.patch.object(test_cmake_staticlib, "host_triple", return_value="x86_64-unknown-linux-gnu"),
            mock.patch.object(
                test_cmake_staticlib,
                "test_real_cargo_layering_and_incremental",
                side_effect=lambda _sub, _tri: run_one("real_cargo"),
            ),
            mock.patch.object(
                test_cmake_staticlib,
                "test_cpus_build_types_env_and_source_header",
                side_effect=lambda _sub, jobs=1: run_one(f"cpus:{jobs}"),
            ),
            mock.patch.object(
                test_cmake_staticlib,
                "test_safety_check_fail_closed_and_warnings",
                side_effect=lambda _sub: run_one("safety_fail"),
            ),
            mock.patch.object(
                test_cmake_staticlib,
                "test_safety_check_toggle_dedup_and_real_validator",
                side_effect=lambda _sub: run_one("safety_toggle"),
            ),
            mock.patch.object(
                test_cmake_staticlib,
                "test_cargo_header_only_ffi_edit",
                side_effect=lambda _sub, _tri: run_one("hdr_ffi"),
            ),
            contextlib.redirect_stdout(stdout),
            contextlib.redirect_stderr(stderr),
        ):
            rc = test_cmake_staticlib.main(["--jobs", "1"])

        self.assertEqual(rc, 0, msg=stderr.getvalue())
        self.assertEqual(peak, 1)
        self.assertEqual(
            order,
            ["real_cargo", "cpus:1", "safety_fail", "safety_toggle", "hdr_ffi"],
        )

    def test_worker_failures_report_tracebacks_and_stderr_cleanly(self) -> None:
        def fail_assertion(_sub: Path) -> None:
            raise AssertionError("safety check probe mismatch")

        def fail_subprocess(_sub: Path, _tri: str) -> None:
            raise subprocess.CalledProcessError(
                returncode=2,
                cmd=["cmake", "--build", "bad"],
                output="build stdout",
                stderr="cmake error detail",
            )

        stdout = io.StringIO()
        stderr = io.StringIO()
        with (
            mock.patch.object(test_cmake_staticlib, "host_triple", return_value="x86_64-unknown-linux-gnu"),
            mock.patch.object(
                test_cmake_staticlib,
                "test_real_cargo_layering_and_incremental",
                side_effect=lambda _sub, _tri: None,
            ),
            mock.patch.object(
                test_cmake_staticlib,
                "test_cpus_build_types_env_and_source_header",
                side_effect=lambda _sub, jobs=1: None,
            ),
            mock.patch.object(
                test_cmake_staticlib,
                "test_safety_check_fail_closed_and_warnings",
                side_effect=fail_assertion,
            ),
            mock.patch.object(
                test_cmake_staticlib,
                "test_safety_check_toggle_dedup_and_real_validator",
                side_effect=lambda _sub: None,
            ),
            mock.patch.object(
                test_cmake_staticlib,
                "test_cargo_header_only_ffi_edit",
                side_effect=fail_subprocess,
            ),
            contextlib.redirect_stdout(stdout),
            contextlib.redirect_stderr(stderr),
        ):
            rc = test_cmake_staticlib.main(["--jobs", "4"])

        self.assertEqual(rc, 1)
        self.assertEqual(stdout.getvalue(), "")
        err = stderr.getvalue()
        self.assertIn("FAIL: test_safety_check_fail_closed_and_warnings", err)
        self.assertIn("safety check probe mismatch", err)
        self.assertIn("Traceback", err)
        self.assertIn("FAIL: test_cargo_header_only_ffi_edit", err)
        self.assertIn("cmake error detail", err)
        self.assertIn("Command failed (exit 2)", err)


if __name__ == "__main__":
    unittest.main()
