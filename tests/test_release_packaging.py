#!/usr/bin/env python3
"""Offline regression tests for parallel SHA-256 packaging, pigz compression, and installer verification."""

from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT_DIR = Path(__file__).resolve().parent.parent
RELEASE_COMMON = ROOT_DIR / "scripts" / "release-common.sh"
PACKAGE_RELEASE = ROOT_DIR / "scripts" / "package-release.sh"
INSTALL_TOOLCHAIN = ROOT_DIR / "scripts" / "install-toolchain.sh"

NOSTD_TARGETS = [
    "tricore-tc162-unknown-none-eabi",
    "tricore-tc18-unknown-none-eabi",
    "rh850-g3m-unknown-none-eabi",
    "rh850-g4mh-unknown-none-eabi",
    "rh850-g3m-unknown-none-ccrh",
    "rh850-g4mh-unknown-none-ccrh",
]

REQUIRED_ARCHIVE_TOOLS = [
    "rustc",
    "cargo",
    "llvm-profdata",
    "llvm-cov",
    "rustauto-self-test",
    "rustauto-up",
    "rustauto-safety-check",
    "rustauto-stack-analyzer",
    "cargo-rustauto-cov",
    "cargo-rustauto-new",
    "rustauto-runner",
    "clangd",
    "clang-tidy",
    "clippy-driver",
    "cargo-clippy",
    "rustfmt",
    "cargo-fmt",
    "rust-analyzer-proc-macro-srv",
]

HELPER_SCRIPTS = [
    "lsl-to-ld.py",
    "cargo-stack-check.sh",
    "verify-tricore-flash-elf.py",
    "clang-tidy-report.py",
]


def _make_executable(path: Path, content: str = "#!/usr/bin/env bash\nexit 0\n") -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    path.chmod(0o755)


def _create_synthetic_archive(archive_dir: Path) -> None:
    tc_dir = archive_dir / "toolchain"
    (tc_dir / "bin").mkdir(parents=True, exist_ok=True)
    (tc_dir / "lib").mkdir(parents=True, exist_ok=True)
    (archive_dir / "scripts").mkdir(parents=True, exist_ok=True)

    for tool in REQUIRED_ARCHIVE_TOOLS:
        _make_executable(tc_dir / "bin" / tool, f"#!/usr/bin/env bash\n# {tool}\nexit 0\n")

    for i in range(12):
        (tc_dir / "lib" / f"libdummy_{i:02d}.rlib").write_bytes(f"payload-{i:02d}-".encode() * 128)

    for helper in HELPER_SCRIPTS:
        _make_executable(archive_dir / "scripts" / helper)
        _make_executable(tc_dir / "scripts" / helper)
    (archive_dir / "scripts" / "elf32_util.py").write_text("# elf32 helper\n", encoding="utf-8")
    (tc_dir / "scripts" / "elf32_util.py").write_text("# elf32 helper\n", encoding="utf-8")

    metadata = "Product: RustAuto Compiler Distribution\nVersion: 0.4.0\n"
    (archive_dir / "BUILD_METADATA.txt").write_text(metadata, encoding="utf-8")
    (tc_dir / "BUILD_METADATA.txt").write_text(metadata, encoding="utf-8")
    sbom = '{"spdxVersion": "SPDX-2.3"}\n'
    (archive_dir / "SBOM.spdx.json").write_text(sbom, encoding="utf-8")
    (tc_dir / "SBOM.spdx.json").write_text(sbom, encoding="utf-8")

    shutil.copy2(INSTALL_TOOLCHAIN, archive_dir / "scripts" / "install-toolchain.sh")

    res = subprocess.run(
        [
            "bash",
            "-euo",
            "pipefail",
            "-c",
            f'source "{RELEASE_COMMON}" && generate_sha256_manifest "{archive_dir}" "{archive_dir}/MANIFEST.sha256"',
        ],
        check=False,
        text=True,
        capture_output=True,
    )
    if res.returncode != 0:
        raise RuntimeError(f"generate_sha256_manifest failed: {res.stderr}")


def _make_sha256sum_logger(bin_dir: Path, log_file: Path) -> None:
    real_sha256sum = shutil.which("sha256sum")
    assert real_sha256sum is not None
    wrapper = bin_dir / "sha256sum"
    wrapper.write_text(
        "#!/usr/bin/env bash\n"
        f'printf "PWD=%s ARGS=%s\\n" "$PWD" "$*" >> "{log_file}"\n'
        f'exec "{real_sha256sum}" "$@"\n',
        encoding="utf-8",
    )
    wrapper.chmod(0o755)


def _make_path_without_pigz(bin_dir: Path) -> str:
    """Create a PATH directory with symlinks to standard tools, excluding pigz."""
    bin_dir.mkdir(parents=True, exist_ok=True)
    needed = [
        "bash",
        "cat",
        "chmod",
        "cp",
        "dirname",
        "env",
        "find",
        "git",
        "grep",
        "gzip",
        "head",
        "ln",
        "mkdir",
        "mktemp",
        "mv",
        "nproc",
        "python3",
        "realpath",
        "rm",
        "sed",
        "sha256sum",
        "sort",
        "split",
        "tar",
        "tr",
        "true",
        "wc",
        "xargs",
    ]
    for cmd in needed:
        resolved = shutil.which(cmd)
        if resolved:
            dst = bin_dir / cmd
            if not dst.exists():
                dst.symlink_to(resolved)
    return str(bin_dir)


class TestReleasePackaging(unittest.TestCase):
    def test_generate_sha256_manifest_deterministic_and_matches_serial(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            data_dir = root / "tree"
            for subdir in ("a", "b/nested", "c"):
                (data_dir / subdir).mkdir(parents=True, exist_ok=True)
                for idx in range(6):
                    (data_dir / subdir / f"file_{idx}.bin").write_bytes(
                        f"{subdir}:{idx}\n".encode() * 64
                    )

            serial = subprocess.run(
                "find . -type f ! -name MANIFEST.sha256 | LC_ALL=C sort | xargs sha256sum",
                shell=True,
                cwd=data_dir,
                check=True,
                capture_output=True,
                text=True,
            ).stdout

            for jobs in ("1", "4"):
                out_manifest = root / f"MANIFEST_{jobs}.sha256"
                env = os.environ.copy()
                env["RUSTAUTO_JOBS"] = jobs
                res = subprocess.run(
                    [
                        "bash",
                        "-euo",
                        "pipefail",
                        "-c",
                        f'source "{RELEASE_COMMON}" && generate_sha256_manifest "{data_dir}" "{out_manifest}"',
                    ],
                    env=env,
                    check=False,
                    text=True,
                    capture_output=True,
                )
                self.assertEqual(res.returncode, 0, msg=res.stderr)
                self.assertEqual(out_manifest.read_text(encoding="utf-8"), serial)

            empty_dir = root / "empty"
            empty_dir.mkdir()
            res_empty = subprocess.run(
                [
                    "bash",
                    "-euo",
                    "pipefail",
                    "-c",
                    f'source "{RELEASE_COMMON}" && generate_sha256_manifest "{empty_dir}" "{root}/empty.sha256"',
                ],
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(res_empty.returncode, 0)

    def test_package_release_reproducible_with_pigz_and_gzip_fallback(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            fake_repo = root / "repo"
            fake_repo.mkdir()
            for name in ("targets", "patches", "cmake", "bsp", "qualification", "scripts", "crates", "Cargo.toml", "Cargo.lock"):
                (fake_repo / name).symlink_to(ROOT_DIR / name)

            for tgt in NOSTD_TARGETS:
                tgt_dir = fake_repo / "build" / "sysroot" / tgt
                tgt_dir.mkdir(parents=True)
                for lib in ("libcore.rlib", "libcompiler_builtins.rlib", "liballoc.rlib"):
                    (tgt_dir / lib).write_bytes(f"{tgt}:{lib}\n".encode() * 32)

            log_dir = root / "sha_wrap"
            log_dir.mkdir()
            sha_log = root / "sha.log"
            _make_sha256sum_logger(log_dir, sha_log)

            base_env = os.environ.copy()
            base_env["SOURCE_DATE_EPOCH"] = "1735689600"
            base_env["RUSTAUTO_VERSION"] = "0.4.0"
            base_env["RUSTAUTO_JOBS"] = "4"
            base_env["CARGO"] = shutil.which("true") or "/bin/true"

            # 1. Run with current PATH (uses pigz if installed) + sha256sum logger
            env_default = base_env.copy()
            env_default["PATH"] = f"{log_dir}:{os.environ['PATH']}"
            out_a = root / "out_a.tar.gz"
            out_b = root / "out_b.tar.gz"
            res = subprocess.run(
                ["bash", str(fake_repo / "scripts" / "package-release.sh"), str(out_a), str(out_b)],
                env=env_default,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res.returncode, 0, msg=res.stderr)
            self.assertEqual(out_a.read_bytes(), out_b.read_bytes(), "Consecutive package-release.sh runs must be byte-identical")

            # Verify no redundant sha256sum -c pass ran during packaging
            log_text = sha_log.read_text(encoding="utf-8")
            self.assertNotIn(" -c ", log_text, "package-release.sh must not run redundant sha256sum -c")

            # Verify archive integrity with gzip -t and tar -xzf + sha256sum -c
            subprocess.run(["gzip", "-t", str(out_a)], check=True)
            extract_dir = root / "extract_default"
            extract_dir.mkdir()
            subprocess.run(["tar", "-xzf", str(out_a), "-C", str(extract_dir)], check=True)
            subprocess.run(
                ["sha256sum", "-c", "--quiet", "MANIFEST.sha256"],
                cwd=extract_dir / "rustauto-0.4.0-linux-x86_64",
                check=True,
            )

            # 2. Run with pigz hidden from PATH (forces gzip -n fallback)
            no_pigz_path = _make_path_without_pigz(root / "no_pigz_bin")
            env_gzip = base_env.copy()
            env_gzip["PATH"] = no_pigz_path
            gz_a = root / "gz_a.tar.gz"
            gz_b = root / "gz_b.tar.gz"
            res_gz = subprocess.run(
                ["bash", str(fake_repo / "scripts" / "package-release.sh"), str(gz_a), str(gz_b)],
                env=env_gzip,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_gz.returncode, 0, msg=res_gz.stderr)
            self.assertEqual(gz_a.read_bytes(), gz_b.read_bytes(), "gzip -n fallback runs must be byte-identical")
            subprocess.run(["gzip", "-t", str(gz_a)], check=True)

    def test_package_release_standalone_sbom_out(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            fake_repo = root / "repo"
            fake_repo.mkdir()
            for name in ("targets", "patches", "cmake", "bsp", "qualification", "scripts", "crates", "Cargo.toml", "Cargo.lock"):
                (fake_repo / name).symlink_to(ROOT_DIR / name)

            for tgt in NOSTD_TARGETS:
                tgt_dir = fake_repo / "build" / "sysroot" / tgt
                tgt_dir.mkdir(parents=True)
                for lib in ("libcore.rlib", "libcompiler_builtins.rlib", "liballoc.rlib"):
                    (tgt_dir / lib).write_bytes(f"{tgt}:{lib}\n".encode() * 32)

            env = os.environ.copy()
            env["SOURCE_DATE_EPOCH"] = "1735689600"
            env["RUSTAUTO_VERSION"] = "0.4.0"
            env["RUSTAUTO_JOBS"] = "4"
            env["CARGO"] = shutil.which("true") or "/bin/true"

            sbom_out = root / "nested" / "release" / "rustauto-0.4.0-linux-x86_64.spdx.json"
            out_a = root / "out_a.tar.gz"
            out_b = root / "out_b.tar.gz"
            res = subprocess.run(
                [
                    "bash",
                    str(fake_repo / "scripts" / "package-release.sh"),
                    "--sbom-out",
                    str(sbom_out),
                    str(out_a),
                    str(out_b),
                ],
                env=env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res.returncode, 0, msg=res.stderr)
            self.assertTrue(sbom_out.is_file(), "Standalone SBOM output file must be created")
            self.assertEqual(out_a.read_bytes(), out_b.read_bytes())

            sbom_bytes = sbom_out.read_bytes()
            sbom_doc = json.loads(sbom_bytes.decode("utf-8"))
            self.assertEqual(sbom_doc.get("spdxVersion"), "SPDX-2.3")

            extract_dir = root / "extract"
            extract_dir.mkdir()
            subprocess.run(["tar", "-xzf", str(out_a), "-C", str(extract_dir)], check=True)
            archived_sbom = extract_dir / "rustauto-0.4.0-linux-x86_64" / "SBOM.spdx.json"
            self.assertTrue(archived_sbom.is_file())
            self.assertEqual(
                sbom_bytes,
                archived_sbom.read_bytes(),
                "Standalone SBOM must be byte-identical to archive SBOM.spdx.json",
            )

            # Passing --sbom-out without a path argument must fail fast
            for bad_args in (
                ["--sbom-out"],
                ["--sbom-out", "--with-toolchain", str(root / "bad.tar.gz")],
            ):
                res_bad = subprocess.run(
                    ["bash", str(fake_repo / "scripts" / "package-release.sh"), *bad_args],
                    env=env,
                    check=False,
                    text=True,
                    capture_output=True,
                )
                self.assertNotEqual(res_bad.returncode, 0, msg=f"Expected failure for args {bad_args}")

    def test_install_toolchain_single_pass_and_corruption_rejection(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            archive = root / "rustauto-0.4.0-linux-x86_64"
            _create_synthetic_archive(archive)

            # 1. Clean staged install with sha256sum invocation tracking
            wrap_dir = root / "wrap_bin"
            wrap_dir.mkdir()
            sha_log = root / "install_sha.log"
            _make_sha256sum_logger(wrap_dir, sha_log)

            env = os.environ.copy()
            env["PATH"] = f"{wrap_dir}:{os.environ['PATH']}"
            env["RUSTAUTO_JOBS"] = "4"

            prefix = root / "installed"
            res = subprocess.run(
                ["bash", str(archive / "scripts" / "install-toolchain.sh"), "--prefix", str(prefix)],
                env=env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res.returncode, 0, msg=res.stderr)
            self.assertTrue((prefix / "MANIFEST.sha256").is_file())
            self.assertEqual(list(root.glob(".rustauto-stage.*")), [])

            # Confirm staged install ran pre-copy verification in archive root and post-copy in STAGE_DIR
            log_lines = sha_log.read_text(encoding="utf-8").splitlines()
            self.assertTrue(any(f"PWD={archive}" in line for line in log_lines))
            self.assertTrue(any(".rustauto-stage." in line for line in log_lines))

            # Verify --verify passes with both 4 and 1 workers
            for jobs in ("4", "1"):
                v_env = os.environ.copy()
                v_env["RUSTAUTO_JOBS"] = jobs
                v_res = subprocess.run(
                    ["bash", str(archive / "scripts" / "install-toolchain.sh"), "--verify", "--prefix", str(prefix)],
                    env=v_env,
                    check=False,
                    text=True,
                    capture_output=True,
                )
                self.assertEqual(v_res.returncode, 0, msg=v_res.stderr)

            # Corrupting an installed file makes --verify fail with parallel workers
            (prefix / "lib" / "libdummy_07.rlib").write_bytes(b"tampered")
            v_fail = subprocess.run(
                ["bash", str(archive / "scripts" / "install-toolchain.sh"), "--verify", "--prefix", str(prefix)],
                env={"PATH": os.environ["PATH"], "RUSTAUTO_JOBS": "4"},
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(v_fail.returncode, 0)

            # 2. Top-level archive file corruption fails before creating PREFIX
            corrupt_top = root / "corrupt_top"
            shutil.copytree(archive, corrupt_top)
            with (corrupt_top / "BUILD_METADATA.txt").open("a", encoding="utf-8") as fh:
                fh.write("\ncorrupted\n")
            top_parent = root / "top_parent"
            top_prefix = top_parent / "prefix"
            res_top = subprocess.run(
                ["bash", str(corrupt_top / "scripts" / "install-toolchain.sh"), "--prefix", str(top_prefix)],
                env={"PATH": os.environ["PATH"], "RUSTAUTO_JOBS": "4"},
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(res_top.returncode, 0)
            self.assertFalse(top_prefix.exists())
            self.assertEqual(list(top_parent.glob(".rustauto-stage.*")) if top_parent.exists() else [], [])

            # 3. ./toolchain/ file corruption fails without touching existing PREFIX and cleans up STAGE_DIR
            for rel_target in ("toolchain/bin/rustc", "toolchain/BUILD_METADATA.txt"):
                corrupt_tc = root / f"corrupt_{Path(rel_target).name}"
                shutil.copytree(archive, corrupt_tc)
                with (corrupt_tc / rel_target).open("a", encoding="utf-8") as fh:
                    fh.write("\ncorrupted\n")

                tc_parent = root / f"parent_{Path(rel_target).name}"
                tc_prefix = tc_parent / "prefix"
                tc_prefix.mkdir(parents=True)
                sentinel = tc_prefix / "SENTINEL"
                sentinel.write_text("unchanged", encoding="utf-8")

                res_tc = subprocess.run(
                    ["bash", str(corrupt_tc / "scripts" / "install-toolchain.sh"), "--prefix", str(tc_prefix)],
                    env={"PATH": os.environ["PATH"], "RUSTAUTO_JOBS": "4"},
                    check=False,
                    text=True,
                    capture_output=True,
                )
                self.assertNotEqual(res_tc.returncode, 0, msg=f"expected failure for corrupted {rel_target}")
                self.assertEqual(sentinel.read_text(encoding="utf-8"), "unchanged")
                self.assertEqual(list(tc_parent.glob(".rustauto-stage.*")), [])

            # 4. In-place install verifies once and rejects corruption
            inplace_ok = root / "inplace_ok"
            shutil.copytree(archive, inplace_ok)
            res_ip = subprocess.run(
                [
                    "bash",
                    str(inplace_ok / "scripts" / "install-toolchain.sh"),
                    "--prefix",
                    str(inplace_ok / "toolchain"),
                ],
                env={"PATH": os.environ["PATH"], "RUSTAUTO_JOBS": "4"},
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_ip.returncode, 0, msg=res_ip.stderr)

            inplace_bad = root / "inplace_bad"
            shutil.copytree(archive, inplace_bad)
            (inplace_bad / "toolchain" / "lib" / "libdummy_03.rlib").write_bytes(b"corrupt")
            res_ip_bad = subprocess.run(
                [
                    "bash",
                    str(inplace_bad / "scripts" / "install-toolchain.sh"),
                    "--prefix",
                    str(inplace_bad / "toolchain"),
                ],
                env={"PATH": os.environ["PATH"], "RUSTAUTO_JOBS": "4"},
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(res_ip_bad.returncode, 0)


if __name__ == "__main__":
    unittest.main()
