#!/usr/bin/env python3
"""Regression tests for incremental QEMU trace tailing in scripts/c-differential-qemu.py."""

import importlib.util
import os
import stat
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT_PATH = ROOT / "scripts" / "c-differential-qemu.py"


def load_cdiff_module():
    spec = importlib.util.spec_from_file_location("c_differential_qemu", str(SCRIPT_PATH))
    mod = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(mod)
    return mod


cdiff = load_cdiff_module()


SAMPLE_TRACE = (
    "PC: 80000000 PSW: 00000b80 ICR: 00000000\n"
    "GPR A08: 00000000 00000000 d0006f40 80000c6e\n"
    "GPR D00: d0006ff4 000000b6 00a0903e fffffff0\n"
    "PC: 8000036e PSW: 08000b82 ICR: 00000000\n"
    "GPR A08: 00000000 00000000 d0006f40 80000c6e\n"
    "GPR D00: d0006ff4 00000000 00001234 00000000\n"
    "PC: 80000c6e PSW: 08000b82 ICR: 00000000\n"
    "GPR D00: d0006ff4 00000000 0000c7d9 00000000\n"
    "PC: 80000c6e PSW: 08000b82 ICR: 00000000\n"
    "GPR D00: d0006ff4 00000000 0000beef"  # intentionally unterminated
)


class TestIncrementalQemuTraceTailing(unittest.TestCase):
    def test_streaming_parser_matches_parse_d2_at_pc_across_chunk_sizes(self):
        target_pc = 0x80000C6E
        expected = cdiff.parse_d2_at_pc(SAMPLE_TRACE, target_pc)
        self.assertEqual(expected, 0xC7D9)

        for chunk_size in (1, 2, 3, 5, 7, 13, 29, 64, 128, len(SAMPLE_TRACE)):
            parser = cdiff.TraceStreamParser(target_pc)
            for i in range(0, len(SAMPLE_TRACE), chunk_size):
                parser.feed(SAMPLE_TRACE[i : i + chunk_size])
            self.assertEqual(
                parser.d2_value,
                expected,
                f"chunk_size={chunk_size} produced {parser.d2_value!r} != {expected!r}",
            )

    def test_streaming_parser_ignores_unterminated_and_a08_noise(self):
        parser = cdiff.TraceStreamParser(0x80000C6E)
        parser.feed("PC: 8000036e PSW: 08000b82\n")
        parser.feed("GPR A08: 00000000 00000000 d0006f40 80000c6e\n")
        parser.feed("GPR D00: d0006ff4 000000b6 00a0903e fffffff0\n")
        self.assertIsNone(parser.d2_value)

        parser.feed("PC: 8000")
        parser.feed("0c6e PSW: 08000b82\nGPR D00: d0006ff4 00000000 0000c7d9 00000000")
        self.assertIsNone(parser.d2_value)
        parser.feed("\n")
        self.assertEqual(parser.d2_value, 0xC7D9)

    def test_tailer_reads_o_of_t_bytes_and_enforces_cap(self):
        with tempfile.TemporaryDirectory(prefix="rustauto-py-tailer-") as td:
            log_path = os.path.join(td, "trace.log")
            noise_block = (
                "PC: 80000004 PSW: 00000b80 ICR: 00000000\n"
                "GPR D00: d0006ff4 00000000 00000001 00000000\n"
            ).encode("ascii")
            final_block = (
                "PC: 80000c6e PSW: 08000b82 ICR: 00000000\n"
                "GPR D00: d0006ff4 00000000 0000002a 00000000\n"
            ).encode("ascii")

            total_written = 0
            with cdiff.TraceLogTailer(log_path, 0x80000C6E) as tailer:
                # Safe before file creation.
                self.assertIsNone(tailer.drain())
                self.assertEqual(tailer.bytes_read, 0)

                with open(log_path, "wb") as writer:
                    for _ in range(25):
                        writer.write(noise_block * 20)
                        writer.flush()
                        total_written += len(noise_block) * 20
                        self.assertIsNone(tailer.drain())
                        self.assertEqual(tailer.bytes_read, total_written)

                    # Split final_block across two flushes.
                    mid = len(final_block) - 10
                    writer.write(final_block[:mid])
                    writer.flush()
                    total_written += mid
                    self.assertIsNone(tailer.drain())
                    self.assertEqual(tailer.bytes_read, total_written)

                    writer.write(final_block[mid:])
                    writer.flush()
                    total_written += len(final_block) - mid
                    val = tailer.drain()
                    self.assertEqual(val, 0x2A)
                    self.assertEqual(tailer.bytes_read, total_written)

            # File descriptor must be closed upon context exit.
            self.assertIsNone(tailer._fh)

            # Verify 32 MiB cap constant and max_bytes enforcement.
            self.assertEqual(cdiff.MAX_TRACE_LOG_BYTES, 32 * 1024 * 1024)
            with cdiff.TraceLogTailer(log_path, 0x8000FFFF, max_bytes=256) as capped:
                self.assertIsNone(capped.drain())
                self.assertEqual(capped.bytes_read, 256)

    def test_run_qemu_tricore_with_mock_qemu_binary(self):
        with tempfile.TemporaryDirectory(prefix="rustauto-mock-qemu-") as td:
            mock_bin = os.path.join(td, "qemu-system-tricore")
            elf_path = os.path.join(td, "dummy.elf")
            Path(elf_path).write_bytes(b"\x7fELF")

            # Mock qemu-system-tricore that writes trace chunks across poll ticks.
            Path(mock_bin).write_text(
                f"#!{sys.executable}\n"
                "import sys, time\n"
                "args = sys.argv[1:]\n"
                "log_path = args[args.index('-D') + 1]\n"
                "with open(log_path, 'w', encoding='ascii') as f:\n"
                "    f.write('PC: 80000000 PSW: 00000b80 ICR: 00000000\\n')\n"
                "    f.write('GPR D00: 00000000 00000000 00000001 00000000\\n')\n"
                "    f.flush()\n"
                "    time.sleep(0.03)\n"
                "    f.write('PC: 80000004 PSW: 00000b80 ICR: 00000000\\n')\n"
                "    f.write('GPR D00: 00000000 00000000 00000005')\n"
                "    f.flush()\n"
                "    time.sleep(0.03)\n"
                "    f.write(' 00000000\\n')\n"
                "    f.flush()\n"
                "    time.sleep(2.0)\n",
                encoding="utf-8",
            )
            os.chmod(mock_bin, os.stat(mock_bin).st_mode | stat.S_IXUSR)

            old_path = os.environ.get("PATH", "")
            os.environ["PATH"] = f"{td}:{old_path}"
            try:
                got = cdiff.run_qemu_tricore(elf_path, 0x80000004, timeout_s=2.0)
                self.assertEqual(got, 5)
            finally:
                os.environ["PATH"] = old_path

    def test_rh850_streaming_parser_and_mock_qemu(self):
        sample = (
            "pc=0x00000000 psw=0x00000020 rbase=0x00000000\n"
            "r8 =0x00000000 r9 =0x00000000 r10=0x00000011 r11=0x00000000\n"
            "pc=0x00001646 psw=0x00010020 rbase=0x00000000\n"
            "r8 =0x00000000 r9 =0x00000000 r10=0x0000006c r11=0x00000000\n"
        )
        self.assertEqual(cdiff.parse_r10_at_pc(sample, 0x1646), 0x6C)
        for chunk in (1, 3, 7, 19, len(sample)):
            p = cdiff.Rh850TraceStreamParser(0x1646)
            for i in range(0, len(sample), chunk):
                p.feed(sample[i : i + chunk])
            self.assertEqual(p.r10_value, 0x6C)

        with tempfile.TemporaryDirectory(prefix="rustauto-mock-rh850-") as td:
            mock_bin = os.path.join(td, "qemu-system-rh850")
            elf_path = os.path.join(td, "dummy.elf")
            Path(elf_path).write_bytes(b"\x7fELF")
            Path(mock_bin).write_text(
                f"#!{sys.executable}\n"
                "import sys, time\n"
                "args = sys.argv[1:]\n"
                "log_path = args[args.index('-D') + 1]\n"
                "with open(log_path, 'w', encoding='ascii') as f:\n"
                "    f.write('pc=0x00001400 psw=0x00000020\\n')\n"
                "    f.write('r8 =0x00000000 r9 =0x00000000 r10=0x00000001 r11=0x00000000\\n')\n"
                "    f.flush()\n"
                "    time.sleep(0.03)\n"
                "    f.write('pc=0x00001646 psw=0x00010020\\n')\n"
                "    f.write('r8 =0x00000000 r9 =0x00000000 r10=0x0000014f r11=0x00000000\\n')\n"
                "    f.flush()\n"
                "    time.sleep(2.0)\n",
                encoding="utf-8",
            )
            os.chmod(mock_bin, os.stat(mock_bin).st_mode | stat.S_IXUSR)
            got = cdiff.run_qemu_rh850(elf_path, 0x1646, timeout_s=2.0, qemu_bin=mock_bin)
            self.assertEqual(got, 335)


class TestDirectQemuUtilImports(unittest.TestCase):
    """Direct import tests for scripts/qemu_util.py and c-differential-qemu.py re-exports."""

    @classmethod
    def setUpClass(cls) -> None:
        scripts_dir = str(ROOT / "scripts")
        if scripts_dir not in sys.path:
            sys.path.insert(0, scripts_dir)
        import qemu_util

        cls.qemu_util = qemu_util

    def test_public_exports_and_cdiff_compatibility_aliases(self) -> None:
        expected_symbols = (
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
        )
        for name in expected_symbols:
            self.assertTrue(hasattr(self.qemu_util, name), f"qemu_util missing {name}")
            self.assertTrue(hasattr(cdiff, name), f"c-differential-qemu missing re-export {name}")
            self.assertIs(
                getattr(cdiff, name),
                getattr(self.qemu_util, name),
                f"c-differential-qemu.{name} is not an alias of qemu_util.{name}",
            )

    def test_direct_tricore_and_rh850_tailers_and_parsers(self) -> None:
        qu = self.qemu_util
        self.assertEqual(qu.parse_d2_at_pc(SAMPLE_TRACE, 0x80000C6E), 0xC7D9)

        rh_sample = (
            "pc=0x00000000 psw=0x00000020\n"
            "r8 =0x00000000 r9 =0x00000000 r10=0x00000011 r11=0x00000000\n"
            "pc=0x00001646 psw=0x00010020\n"
            "r8 =0x00000000 r9 =0x00000000 r10=0x000000ab r11=0x00000000\n"
        )
        self.assertEqual(qu.parse_r10_at_pc(rh_sample, 0x1646), 0xAB)

        with tempfile.TemporaryDirectory(prefix="rustauto-direct-tailer-") as td:
            log_path = os.path.join(td, "rh850.log")
            with qu.Rh850TraceLogTailer(log_path, 0x1646) as tailer:
                self.assertIsNone(tailer.drain())
                with open(log_path, "wb") as f:
                    f.write(rh_sample.encode("ascii"))
                    f.flush()
                self.assertEqual(tailer.drain(), 0xAB)
                self.assertEqual(tailer.bytes_read, len(rh_sample))
            self.assertIsNone(tailer._fh)

            with qu.Rh850TraceLogTailer(log_path, 0x9999, max_bytes=32) as capped:
                self.assertIsNone(capped.drain())
                self.assertEqual(capped.bytes_read, 32)

    def test_timeout_error_messages_preserved(self) -> None:
        qu = self.qemu_util
        with tempfile.TemporaryDirectory(prefix="rustauto-timeout-qemu-") as td:
            mock_bin = os.path.join(td, "mock-qemu")
            elf_path = os.path.join(td, "dummy.elf")
            Path(elf_path).write_bytes(b"\x7fELF")
            Path(mock_bin).write_text(
                f"#!{sys.executable}\nimport time\ntime.sleep(2.0)\n",
                encoding="utf-8",
            )
            os.chmod(mock_bin, os.stat(mock_bin).st_mode | stat.S_IXUSR)

            with self.assertRaisesRegex(
                RuntimeError, r"QEMU timeout waiting for PC=0x80000004 on "
            ):
                qu.run_qemu_tricore(elf_path, 0x80000004, timeout_s=0.05, qemu_bin=mock_bin)

            with self.assertRaisesRegex(
                RuntimeError, r"RH850 QEMU timeout waiting for PC=0x00001646 on "
            ):
                qu.run_qemu_rh850(elf_path, 0x1646, timeout_s=0.05, qemu_bin=mock_bin)


if __name__ == "__main__":
    unittest.main()
