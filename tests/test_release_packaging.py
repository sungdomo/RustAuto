#!/usr/bin/env python3
"""Offline regression tests for parallel SHA-256 packaging, pigz compression, and installer verification."""

from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT_DIR = Path(__file__).resolve().parent.parent
RELEASE_COMMON = ROOT_DIR / "scripts" / "release-common.sh"
PACKAGE_RELEASE = ROOT_DIR / "scripts" / "package-release.sh"
INSTALL_TOOLCHAIN = ROOT_DIR / "scripts" / "install-toolchain.sh"
TEST_RELEASE_TARBALL = ROOT_DIR / "scripts" / "test-release-tarball.sh"

STD_TARGETS = [
    "tricore-tc162-unknown-rustauto-eabi",
    "tricore-tc18-unknown-rustauto-eabi",
    "rh850-g3m-unknown-rustauto-eabi",
    "rh850-g4mh-unknown-rustauto-eabi",
]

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
    "rustauto-image",
    "rustauto-size",
    "rustauto-prof",
    "rustauto-a2l",
    "clangd",
    "clang-tidy",
    "clippy-driver",
    "cargo-clippy",
    "rustfmt",
    "cargo-fmt",
    "bindgen",
    "cbindgen",
    "rust-analyzer-proc-macro-srv",
    "rust-gdb",
]

HELPER_SCRIPTS = [
    "lsl-to-ld.py",
    "rlink-to-ld.py",
    "cargo-stack-check.sh",
    "verify-tricore-flash-elf.py",
    "clang-tidy-report.py",
    "clippy-report.py",
    "run-qkit.py",
    "verify-traceability.py",
    "test-fls-validation.py",
    "test-core-alloc.py",
    "audit-target-libs.py",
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
    (tc_dir / "lib" / "libclang.so").write_bytes(b"\x7fELFmock-libclang")

    for i in range(12):
        (tc_dir / "lib" / f"libdummy_{i:02d}.rlib").write_bytes(f"payload-{i:02d}-".encode() * 128)

    for helper in HELPER_SCRIPTS:
        _make_executable(archive_dir / "scripts" / helper)
        _make_executable(tc_dir / "scripts" / helper)
    (archive_dir / "scripts" / "cli_util.py").write_text("# cli_util helper\n", encoding="utf-8")
    (archive_dir / "scripts" / "qemu_util.py").write_text("# qemu_util helper\n", encoding="utf-8")
    (tc_dir / "scripts" / "cli_util.py").write_text("# cli_util helper\n", encoding="utf-8")
    (tc_dir / "scripts" / "qemu_util.py").write_text("# qemu_util helper\n", encoding="utf-8")
    (archive_dir / "scripts" / "elf32_util.py").write_text("# elf32 helper\n", encoding="utf-8")
    (tc_dir / "scripts" / "elf32_util.py").write_text("# elf32 helper\n", encoding="utf-8")
    for base in (archive_dir / "scripts", tc_dir / "scripts"):
        (base / "rustauto_tools").mkdir(parents=True, exist_ok=True)
        (base / "rustauto_tools" / "__init__.py").write_text("# rustauto_tools\n", encoding="utf-8")
        (base / "rustauto_tools" / "compliance.py").write_text("# compliance helper\n", encoding="utf-8")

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
            for name in ("targets", "patches", "cmake", "bsp", "qualification", "scripts", "tests", "crates", "Cargo.toml", "Cargo.lock"):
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

            # Verify bundled AURIX LSL library is packaged into the release archive
            extracted_pkg = extract_dir / "rustauto-0.4.0-linux-x86_64"
            for lsl_name in (
                "arch_tricore.lsl",
                "tc27x.lsl",
                "tc3xx.lsl",
                "tc37x.lsl",
                "tc39x.lsl",
                "tc4dx.lsl",
            ):
                self.assertTrue(
                    (extracted_pkg / "bsp" / "common" / "lsl" / lsl_name).is_file(),
                    f"release archive missing bsp/common/lsl/{lsl_name}",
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
            for name in ("targets", "patches", "cmake", "bsp", "qualification", "scripts", "tests", "crates", "Cargo.toml", "Cargo.lock"):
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

            # Confirm staged install ran pre-copy verification in archive root and PREBUILT_DIR (never in STAGE_DIR)
            log_lines = sha_log.read_text(encoding="utf-8").splitlines()
            self.assertTrue(any(f"PWD={archive}" in line for line in log_lines))
            self.assertTrue(any(f"PWD={archive / 'toolchain'}" in line for line in log_lines))
            self.assertFalse(any(".rustauto-stage." in line for line in log_lines))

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

            # 3b. Corrupted ./toolchain/ fails before invoking cp -a or creating parent/stage dirs
            corrupt_fast = root / "corrupt_fast"
            shutil.copytree(archive, corrupt_fast)
            with (corrupt_fast / "toolchain" / "BUILD_METADATA.txt").open("a", encoding="utf-8") as fh:
                fh.write("\ncorrupted-fast\n")
            cp_wrap_dir = root / "cp_wrap_bin"
            cp_wrap_dir.mkdir()
            cp_log = root / "cp_calls.log"
            real_cp = shutil.which("cp")
            assert real_cp is not None
            _make_executable(
                cp_wrap_dir / "cp",
                "#!/usr/bin/env bash\n"
                f'printf "%s\\n" "$*" >> "{cp_log}"\n'
                f'exec "{real_cp}" "$@"\n',
            )
            fast_parent = root / "fast_parent"
            fast_prefix = fast_parent / "prefix"
            res_fast = subprocess.run(
                ["bash", str(corrupt_fast / "scripts" / "install-toolchain.sh"), "--prefix", str(fast_prefix)],
                env={"PATH": f"{cp_wrap_dir}:{os.environ['PATH']}", "RUSTAUTO_JOBS": "4"},
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(res_fast.returncode, 0)
            self.assertFalse(fast_prefix.exists())
            self.assertFalse(fast_parent.exists(), "parent dir should not be created on pre-copy checksum failure")
            self.assertFalse(cp_log.exists(), "cp should not be invoked when ./toolchain/ checksum fails pre-copy")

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

    def test_clone_archive_dir_hardlinks_unlink_safety_and_fallback(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            pkg_dir = root / "rustauto-0.4.0-linux-x86_64"
            _create_synthetic_archive(pkg_dir)

            orig_top_sha = hashlib.sha256((pkg_dir / "BUILD_METADATA.txt").read_bytes()).hexdigest()
            orig_tc_sha = hashlib.sha256((pkg_dir / "toolchain" / "BUILD_METADATA.txt").read_bytes()).hexdigest()
            orig_manifest = (pkg_dir / "MANIFEST.sha256").read_bytes()

            # 1. Hardlink clone shares inodes for untouched files, and unlinking before edit preserves PKG_DIR
            clone_dir = root / "clone_pkg"
            res = subprocess.run(
                [
                    "bash",
                    "-euo",
                    "pipefail",
                    "-c",
                    f'source "{RELEASE_COMMON}" && clone_archive_dir "{pkg_dir}" "{clone_dir}"',
                ],
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res.returncode, 0, msg=res.stderr)
            self.assertEqual(
                (pkg_dir / "toolchain" / "lib" / "libdummy_00.rlib").stat().st_ino,
                (clone_dir / "toolchain" / "lib" / "libdummy_00.rlib").stat().st_ino,
                "clone_archive_dir should hardlink files on the same filesystem",
            )

            # Simulate tamper and upgrade edits with unlink-before-write
            for rel in ("BUILD_METADATA.txt", "toolchain/BUILD_METADATA.txt"):
                target = clone_dir / rel
                target.unlink()
                target.write_text("Product: RustAuto Compiler Distribution\nVersion: 0.4.0-upgrade\n", encoding="utf-8")

            self.assertEqual(
                hashlib.sha256((pkg_dir / "BUILD_METADATA.txt").read_bytes()).hexdigest(),
                orig_top_sha,
            )
            self.assertEqual(
                hashlib.sha256((pkg_dir / "toolchain" / "BUILD_METADATA.txt").read_bytes()).hexdigest(),
                orig_tc_sha,
            )
            self.assertEqual((pkg_dir / "MANIFEST.sha256").read_bytes(), orig_manifest)

            # 2. Fallback to cp -a when cp -al fails (e.g. filesystem without hardlink support)
            cp_wrap = root / "no_hardlink_bin"
            cp_wrap.mkdir()
            real_cp = shutil.which("cp")
            assert real_cp is not None
            _make_executable(
                cp_wrap / "cp",
                "#!/usr/bin/env bash\n"
                'if [[ "${1:-}" == "-al" ]]; then exit 1; fi\n'
                f'exec "{real_cp}" "$@"\n',
            )
            fallback_dir = root / "fallback_pkg"
            fb_env = os.environ.copy()
            fb_env["PATH"] = f"{cp_wrap}:{os.environ['PATH']}"
            res_fb = subprocess.run(
                [
                    "bash",
                    "-euo",
                    "pipefail",
                    "-c",
                    f'source "{RELEASE_COMMON}" && clone_archive_dir "{pkg_dir}" "{fallback_dir}"',
                ],
                env=fb_env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_fb.returncode, 0, msg=res_fb.stderr)
            self.assertNotEqual(
                (pkg_dir / "toolchain" / "lib" / "libdummy_00.rlib").stat().st_ino,
                (fallback_dir / "toolchain" / "lib" / "libdummy_00.rlib").stat().st_ino,
                "fallback should copy distinct inodes when cp -al fails",
            )

    def test_patch_sha256_manifest_matches_full_generate_and_passes_installer(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            pkg_dir = root / "rustauto-0.4.0-linux-x86_64"
            _create_synthetic_archive(pkg_dir)
            orig_manifest = (pkg_dir / "MANIFEST.sha256").read_bytes()

            upgrade_dir = root / "upgrade-pkg"
            res_clone = subprocess.run(
                [
                    "bash",
                    "-euo",
                    "pipefail",
                    "-c",
                    f'source "{RELEASE_COMMON}" && clone_archive_dir "{pkg_dir}" "{upgrade_dir}"',
                ],
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_clone.returncode, 0, msg=res_clone.stderr)

            for rel in ("BUILD_METADATA.txt", "toolchain/BUILD_METADATA.txt"):
                (upgrade_dir / rel).unlink()
                (upgrade_dir / rel).write_text(
                    "Product: RustAuto Compiler Distribution\nVersion: 0.4.0-upgrade\n",
                    encoding="utf-8",
                )

            wrap_dir = root / "sha_wrap"
            wrap_dir.mkdir()
            sha_log = root / "patch_sha.log"
            _make_sha256sum_logger(wrap_dir, sha_log)
            env = os.environ.copy()
            env["PATH"] = f"{wrap_dir}:{os.environ['PATH']}"

            res_patch = subprocess.run(
                [
                    "bash",
                    "-euo",
                    "pipefail",
                    "-c",
                    f'source "{RELEASE_COMMON}" && patch_sha256_manifest "{upgrade_dir}" '
                    f'"{upgrade_dir}/MANIFEST.sha256" "./BUILD_METADATA.txt" "./toolchain/BUILD_METADATA.txt"',
                ],
                env=env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_patch.returncode, 0, msg=res_patch.stderr)

            # Confirm sha256sum only hashed the 2 modified metadata files
            log_text = sha_log.read_text(encoding="utf-8").strip().splitlines()
            self.assertEqual(len(log_text), 1, f"expected 1 targeted sha256sum call, got {log_text}")
            self.assertIn("./BUILD_METADATA.txt ./toolchain/BUILD_METADATA.txt", log_text[0])

            # Confirm PKG_DIR/MANIFEST.sha256 was not mutated
            self.assertEqual((pkg_dir / "MANIFEST.sha256").read_bytes(), orig_manifest)

            # Confirm patched manifest matches a full generate_sha256_manifest byte-for-byte
            full_manifest = root / "FULL_MANIFEST.sha256"
            res_full = subprocess.run(
                [
                    "bash",
                    "-euo",
                    "pipefail",
                    "-c",
                    f'source "{RELEASE_COMMON}" && generate_sha256_manifest "{upgrade_dir}" "{full_manifest}"',
                ],
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_full.returncode, 0, msg=res_full.stderr)
            self.assertEqual(
                (upgrade_dir / "MANIFEST.sha256").read_bytes(),
                full_manifest.read_bytes(),
                "patched manifest must match full generate_sha256_manifest byte-for-byte",
            )

            # Confirm patched archive passes install-toolchain.sh verification
            upgrade_prefix = root / "upgrade_installed"
            res_inst = subprocess.run(
                ["bash", str(upgrade_dir / "scripts" / "install-toolchain.sh"), "--prefix", str(upgrade_prefix)],
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_inst.returncode, 0, msg=res_inst.stderr)

    def test_release_tarball_script_end_to_end_parallel_and_elf_dwarf_checks(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            pkg_name = "rustauto-0.4.0-linux-x86_64"
            pkg_dir = root / "stage" / pkg_name
            tc_dir = pkg_dir / "toolchain"

            # Populate full synthetic archive layout required by test-release-tarball.sh
            _create_synthetic_archive(pkg_dir)
            for extra_bin in ("clang", "clang++", "lld"):
                _make_executable(tc_dir / "bin" / extra_bin)
            _make_executable(tc_dir / "libexec" / "rust-analyzer-proc-macro-srv")

            # Use the real rustauto-up binary so post-delete lifecycle checks run faithfully.
            rustauto_up_bin = ROOT_DIR / "target" / "debug" / "rustauto-up"
            if not rustauto_up_bin.is_file():
                subprocess.run(
                    ["cargo", "build", "-p", "rustauto-targets", "--bin", "rustauto-up"],
                    cwd=ROOT_DIR,
                    check=True,
                )
            shutil.copy2(rustauto_up_bin, tc_dir / "bin" / "rustauto-up")

            # Use real run-qkit.py, cli_util.py, qemu_util.py, and elf32_util.py so test-release-tarball.sh exercises them end-to-end.
            for helper_name in ("run-qkit.py", "cli_util.py", "qemu_util.py", "elf32_util.py"):
                for dst_dir in (pkg_dir / "scripts", tc_dir / "scripts"):
                    shutil.copy2(ROOT_DIR / "scripts" / helper_name, dst_dir / helper_name)

            # Build a minimal ELF32 object containing .stack_sizes and a _halt symbol
            # so mock rustc satisfies both QKit compile checks and --qemu-tricore.
            scripts_dir = str(ROOT_DIR / "scripts")
            if scripts_dir not in sys.path:
                sys.path.insert(0, scripts_dir)
            import elf32_util

            mock_obj_hex = elf32_util.build_elf32(
                e_type=elf32_util.ET_REL,
                e_machine=elf32_util.EM_TRICORE,
                sections=(elf32_util.Elf32SectionSpec(name=".stack_sizes"),),
                symbols=(
                    elf32_util.Elf32SymbolSpec(
                        name="_halt", st_value=0x80000100, st_size=4, st_info=0x10
                    ),
                ),
            ).hex()
            _make_executable(
                tc_dir / "bin" / "rustc",
                f"#!{sys.executable}\n"
                "import pathlib, sys\n"
                "args = sys.argv[1:]\n"
                "src = next((a for a in args if a.endswith('.rs')), '')\n"
                "if src.endswith('bad.rs'):\n"
                "    sys.stderr.write('error: expected identifier\\n')\n"
                "    sys.exit(1)\n"
                "if '-o' in args:\n"
                "    out = args[args.index('-o') + 1]\n"
                f"    pathlib.Path(out).write_bytes(bytes.fromhex({mock_obj_hex!r}))\n"
                "sys.exit(0)\n",
            )
            _make_executable(
                tc_dir / "bin" / "rustauto-self-test",
                f"#!{sys.executable}\n"
                "import json, sys\n"
                "if '--json' in sys.argv[1:]:\n"
                "    print(json.dumps({\n"
                "        'schema_version': '1',\n"
                "        'tool': 'rustauto-self-test',\n"
                "        'passed': True,\n"
                "        'exit_code': 0,\n"
                "        'checks': [{'category': 'manifest', 'exit_code': 0, 'status': 'pass'}],\n"
                "        'warnings': [],\n"
                "    }))\n"
                "sys.exit(0)\n",
            )
            _make_executable(
                tc_dir / "bin" / "rustauto-safety-check",
                f"#!{sys.executable}\n"
                "import json, os, pathlib, sys\n"
                "args = sys.argv[1:]\n"
                "if any(a in ('--help', '--version', '--check-specs') for a in args):\n"
                "    sys.exit(0)\n"
                "tgt = args[args.index('--target') + 1] if '--target' in args else ''\n"
                "if tgt.startswith('rh850-') and os.environ.get('RUSTAUTO_ACK_HOST_ONLY_TARGET') != '1':\n"
                "    sys.stderr.write('KB-001: set RUSTAUTO_ACK_HOST_ONLY_TARGET=1\\n')\n"
                "    sys.exit(1)\n"
                "if 'panic=unwind' in args:\n"
                "    sys.stderr.write(\"target requires '-C panic=abort', got '-C panic=unwind'\\n\")\n"
                "    sys.exit(1)\n"
                "if '-C' in args and 'overflow-checks=yes' not in args:\n"
                "    sys.stderr.write(\"release build disables overflow checks; pass '-C overflow-checks=yes'\\n\")\n"
                "    sys.exit(1)\n"
                "mp = os.environ.get('RUSTAUTO_AUDIT_MANIFEST')\n"
                "if mp:\n"
                "    pathlib.Path(mp).write_text(json.dumps({'ok': True}), encoding='utf-8')\n"
                "sys.exit(0)\n",
            )

            rust_src = tc_dir / "lib" / "rustlib" / "src" / "rust" / "library"
            for req_src in ("core/src/lib.rs", "alloc/src/lib.rs", "std/src/lib.rs", "proc_macro/src/lib.rs"):
                p = rust_src / req_src
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("// stub\n", encoding="utf-8")

            share_dir = tc_dir / "share" / "rustauto"
            for req_share in (
                "bsp/common/tricore_startup.inc",
                "bsp/common/rh850_startup.inc",
                "bsp/tricore-tc3xx/start.s",
                "bsp/tricore-tc3xx/memory.x",
                "bsp/tricore-tc4xx/start.s",
                "bsp/tricore-tc4xx/memory.x",
                "bsp/rh850-u2x/start.s",
                "bsp/rh850-u2x/memory.x",
                "cmake/tricore-rustauto.cmake",
                "cmake/rh850-rustauto.cmake",
                "qualification/SAFETY_MANUAL.md",
                "validation/val_fls_suite.rs",
                "validation/val_fls_panic_abort.rs",
                "validation/val_fls_stack_canary.rs",
                "validation/val_compiler_builtins.rs",
                "validation/val_core_alloc_suite.rs",
                "validation/nostd_test_harness.rs",
                "crates/rustauto-cc/Cargo.toml",
                "crates/rustauto-bmhd/Cargo.toml",
                "crates/rustauto-profile/Cargo.toml",
                "crates/rustauto-tricore/Cargo.toml",
                "crates/rustauto-rh850/Cargo.toml",
            ):
                p = share_dir / req_share
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("# stub\n", encoding="utf-8")

            shutil.copytree(ROOT_DIR / "bsp" / "common" / "lsl", pkg_dir / "bsp" / "common" / "lsl")
            shutil.copytree(ROOT_DIR / "bsp" / "common" / "lsl", share_dir / "bsp" / "common" / "lsl")
            shutil.copy2(ROOT_DIR / "scripts" / "lsl-to-ld.py", pkg_dir / "scripts" / "lsl-to-ld.py")
            shutil.copy2(ROOT_DIR / "scripts" / "lsl-to-ld.py", tc_dir / "scripts" / "lsl-to-ld.py")
            shutil.copy2(ROOT_DIR / "scripts" / "elf32_util.py", pkg_dir / "scripts" / "elf32_util.py")
            shutil.copy2(ROOT_DIR / "scripts" / "elf32_util.py", tc_dir / "scripts" / "elf32_util.py")

            for tgt in NOSTD_TARGETS:
                for base in (tc_dir / "lib" / "rustlib" / tgt / "lib", pkg_dir / "sysroot" / tgt):
                    base.mkdir(parents=True, exist_ok=True)
                    for lib in ("libcore.rlib", "libcompiler_builtins.rlib", "liballoc.rlib", "libprofiler_builtins.rlib"):
                        (base / lib).write_bytes(b"rlib")
                    hal = "librustauto_tricore.rlib" if tgt.startswith("tricore-") else "librustauto_rh850.rlib"
                    (base / hal).write_bytes(b"hal")
                    (base / "start.o").write_bytes(b"start-o")
                    (base / "default.ld").write_text("/* default.ld */\n", encoding="utf-8")

            for tgt in STD_TARGETS:
                for base in (tc_dir / "lib" / "rustlib" / tgt / "lib", pkg_dir / "sysroot" / tgt):
                    base.mkdir(parents=True, exist_ok=True)
                    (base / "libstd-deadbeef.rlib").write_bytes(b"std")

            (pkg_dir / "targets").mkdir(parents=True, exist_ok=True)
            (pkg_dir / "patches").mkdir(parents=True, exist_ok=True)
            (pkg_dir / "patches" / "rust-1.101-rustauto.patch").write_text("", encoding="utf-8")
            for demo in ("cargo-nostd-demo", "cargo-std-demo", "cargo-c-ffi-demo", "cargo-multicore-demo"):
                demo_dir = pkg_dir / "examples" / demo
                demo_dir.mkdir(parents=True, exist_ok=True)
                (demo_dir / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "rustauto"\n', encoding="utf-8")
            (pkg_dir / "examples" / "cmake-cpp-demo").mkdir(parents=True, exist_ok=True)

            # Regenerate MANIFEST.sha256 after adding all synthetic files
            res_man = subprocess.run(
                [
                    "bash",
                    "-euo",
                    "pipefail",
                    "-c",
                    f'source "{RELEASE_COMMON}" && generate_sha256_manifest "{pkg_dir}" "{pkg_dir}/MANIFEST.sha256"',
                ],
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_man.returncode, 0, msg=res_man.stderr)

            tarball = root / f"{pkg_name}-full.tar.gz"
            subprocess.run(["tar", "-czf", str(tarball), "-C", str(root / "stage"), pkg_name], check=True)

            # Create mock host tools (rustup, cargo, readelf, llvm-dwarfdump, cmake)
            mock_bin = root / "mock_bin"
            mock_bin.mkdir()
            rustup_state = root / "rustup_state.txt"
            cargo_log = root / "cargo_calls.log"
            readelf_log = root / "readelf_calls.log"
            dwarf_log = root / "dwarf_calls.log"

            _make_executable(
                mock_bin / "rustup",
                "#!/usr/bin/env bash\n"
                "set -euo pipefail\n"
                f'STATE="{rustup_state}"\n'
                'touch "${STATE}"\n'
                'if [[ "${1:-}" == "toolchain" ]]; then\n'
                '  case "${2:-}" in\n'
                '    link)\n'
                '      grep -Fxv "$3" "${STATE}" > "${STATE}.tmp" || true\n'
                '      printf "%s\\n" "$3" >> "${STATE}.tmp"\n'
                '      mv -f "${STATE}.tmp" "${STATE}"\n'
                '      ;;\n'
                '    uninstall)\n'
                '      grep -Fxv "$3" "${STATE}" > "${STATE}.tmp" || true\n'
                '      mv -f "${STATE}.tmp" "${STATE}"\n'
                '      ;;\n'
                '    list)\n'
                '      cat "${STATE}"\n'
                '      ;;\n'
                '  esac\n'
                'fi\n',
            )
            _make_executable(
                mock_bin / "cargo",
                "#!/usr/bin/env bash\n"
                "set -euo pipefail\n"
                'sub="${1:-}"\n'
                'demo="$(basename "$PWD")"\n'
                'if [[ "${sub}" == "fmt" ]]; then exit 0; fi\n'
                'tgt=""\n'
                'args=("$@")\n'
                'for ((i=0; i<${#args[@]}; i++)); do\n'
                '  if [[ "${args[$i]}" == "--target" ]]; then tgt="${args[$((i+1))]}"; fi\n'
                'done\n'
                f'printf "%s %s %s %s\\n" "${{sub}}" "${{demo}}" "${{tgt}}" "${{CARGO_TARGET_DIR:-}}" >> "{cargo_log}"\n'
                'if [[ "${sub}" == "build" ]]; then\n'
                '  out="${CARGO_TARGET_DIR}/${tgt}/release/${demo}"\n'
                '  mkdir -p "$(dirname "${out}")"\n'
                '  printf "ELF:%s:%s\\n" "${demo}" "${tgt}" > "${out}"\n'
                'fi\n',
            )
            _make_executable(
                mock_bin / "readelf",
                "#!/usr/bin/env bash\n"
                "set -euo pipefail\n"
                f'printf "%s\\n" "$*" >> "{readelf_log}"\n'
                'if [[ "${MOCK_BAD_READELF:-0}" == "1" ]]; then\n'
                '  printf "  [ 1] .bss NOBITS d0000000 001000\\n"\n'
                'else\n'
                '  printf "  [ 1] .bss NOBITS 70000000 001000\\n"\n'
                '  if [[ "${MOCK_MISSING_MULTICORE_SECTION:-0}" != "1" ]]; then\n'
                '    printf "  [ 2] .dlmu_bss_tc0 NOBITS 90000000 001000\\n"\n'
                '    printf "  [ 3] .shared_bss NOBITS fe800000 001000\\n"\n'
                '  fi\n'
                'fi\n',
            )
            _make_executable(
                mock_bin / "llvm-dwarfdump",
                "#!/usr/bin/env bash\n"
                "set -euo pipefail\n"
                f'printf "%s\\n" "$*" >> "{dwarf_log}"\n'
                'if [[ "${MOCK_BAD_DWARF:-0}" == "1" ]]; then exit 1; fi\n',
            )
            _make_executable(
                mock_bin / "qemu-system-tricore",
                f"#!{sys.executable}\n"
                "import pathlib, sys\n"
                "args = sys.argv[1:]\n"
                "log_file = pathlib.Path(args[args.index('-D') + 1])\n"
                "log_file.write_text('PC: 80000100\\nGPR D00: 00000000 00000000 0000002a 00000000\\n', encoding='utf-8')\n"
                "sys.exit(0)\n",
            )
            _make_executable(
                mock_bin / "cmake",
                "#!/usr/bin/env bash\n"
                "set -euo pipefail\n"
                'build_dir=""\n'
                'tc_file=""\n'
                'args=("$@")\n'
                'for ((i=0; i<${#args[@]}; i++)); do\n'
                '  if [[ "${args[$i]}" == "-B" ]]; then build_dir="${args[$((i+1))]}"; fi\n'
                '  if [[ "${args[$i]}" == -DCMAKE_TOOLCHAIN_FILE=* ]]; then tc_file="${args[$i]#-DCMAKE_TOOLCHAIN_FILE=}"; fi\n'
                'done\n'
                'prefix="$(dirname "$(dirname "$(dirname "$(dirname "${tc_file}")")")")"\n'
                'mkdir -p "${build_dir}"\n'
                'printf "RUSTAUTO_TOOLCHAIN_DIR:PATH=%s\\nRUSTAUTO_STACK_ANALYZER:FILEPATH=%s/bin/rustauto-stack-analyzer\\nRUSTAUTO_CBINDGEN:FILEPATH=%s/bin/cbindgen\\n" '
                '"${prefix}" "${prefix}" "${prefix}" > "${build_dir}/CMakeCache.txt"\n',
            )

            env = os.environ.copy()
            env["PATH"] = f"{mock_bin}:{os.environ['PATH']}"
            env["RUSTAUTO_JOBS"] = "4"
            env["LLVM_DWARFDUMP"] = str(mock_bin / "llvm-dwarfdump")

            res = subprocess.run(
                ["bash", str(TEST_RELEASE_TARBALL), str(tarball)],
                env=env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res.returncode, 0, msg=f"stdout:\n{res.stdout}\nstderr:\n{res.stderr}")

            # Verify 22 clippy + 22 build invocations with 22 distinct isolated CARGO_TARGET_DIR paths
            cargo_lines = cargo_log.read_text(encoding="utf-8").splitlines()
            clippy_lines = [line for line in cargo_lines if line.startswith("clippy ")]
            build_lines = [line for line in cargo_lines if line.startswith("build ")]
            self.assertEqual(len(clippy_lines), 22)
            self.assertEqual(len(build_lines), 22)
            target_dirs = {line.split()[3] for line in build_lines}
            self.assertEqual(len(target_dirs), 22, "each (demo, target) build must use an isolated CARGO_TARGET_DIR")

            # Verify readelf -S ran 8 times (3 TC18 builds + 6 cargo-multicore-demo builds with 1 overlap)
            # and llvm-dwarfdump --verify ran 22 times
            readelf_lines = readelf_log.read_text(encoding="utf-8").splitlines()
            self.assertEqual(len(readelf_lines), 8)
            tc18_readelf = [line for line in readelf_lines if "tricore-tc18-unknown-none-eabi" in line]
            multicore_readelf = [line for line in readelf_lines if "cargo-multicore-demo" in line]
            self.assertEqual(len(tc18_readelf), 3)
            self.assertEqual(len(multicore_readelf), 6)
            self.assertTrue(
                all(
                    "tricore-tc18-unknown-none-eabi" in line or "cargo-multicore-demo" in line
                    for line in readelf_lines
                )
            )

            dwarf_lines = dwarf_log.read_text(encoding="utf-8").splitlines()
            self.assertEqual(len(dwarf_lines), 22)
            self.assertTrue(all(line.startswith("--verify ") for line in dwarf_lines))

            # Verify exactly 2 shell --verify runs (upgrade version, --prefix);
            # offline archive round-trip verification is executed via native rustauto-up verify.
            verify_lines = [
                line for line in res.stdout.splitlines() if "Verifying installed toolchain integrity" in line
            ]
            self.assertEqual(len(verify_lines), 2, f"expected 2 deduplicated --verify passes, got: {verify_lines}")

            # Verify readelf -S failure fails test-release-tarball.sh
            bad_readelf_env = env.copy()
            bad_readelf_env["MOCK_BAD_READELF"] = "1"
            res_bad_readelf = subprocess.run(
                ["bash", str(TEST_RELEASE_TARBALL), str(tarball)],
                env=bad_readelf_env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(res_bad_readelf.returncode, 0)

            # Verify missing multicore ELF sections fail test-release-tarball.sh
            missing_mc_env = env.copy()
            missing_mc_env["MOCK_MISSING_MULTICORE_SECTION"] = "1"
            res_missing_mc = subprocess.run(
                ["bash", str(TEST_RELEASE_TARBALL), str(tarball)],
                env=missing_mc_env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(res_missing_mc.returncode, 0)

            # Verify llvm-dwarfdump --verify failure fails test-release-tarball.sh
            bad_dwarf_env = env.copy()
            bad_dwarf_env["MOCK_BAD_DWARF"] = "1"
            res_bad_dwarf = subprocess.run(
                ["bash", str(TEST_RELEASE_TARBALL), str(tarball)],
                env=bad_dwarf_env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(res_bad_dwarf.returncode, 0)

    def test_package_release_strips_pycache_deterministically(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            fake_repo = root / "repo"
            fake_repo.mkdir()
            for name in (
                "targets",
                "patches",
                "cmake",
                "qualification",
                "scripts",
                "tests",
                "crates",
                "Cargo.toml",
                "Cargo.lock",
            ):
                (fake_repo / name).symlink_to(ROOT_DIR / name)
            shutil.copytree(ROOT_DIR / "bsp", fake_repo / "bsp")

            pycache_dir = fake_repo / "bsp" / "common" / "__pycache__"
            pycache_dir.mkdir(parents=True, exist_ok=True)
            (pycache_dir / "stale.cpython-314.pyc").write_bytes(b"stale-pyc-a")
            (fake_repo / "bsp" / "common" / "extra.pyc").write_bytes(b"extra-pyc")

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

            out_a = root / "out_a.tar.gz"
            out_b = root / "out_b.tar.gz"
            res_a = subprocess.run(
                ["bash", str(fake_repo / "scripts" / "package-release.sh"), str(out_a)],
                env=env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_a.returncode, 0, msg=res_a.stderr)

            # Mutate bytecode content between runs; output must remain byte-identical.
            (pycache_dir / "stale.cpython-314.pyc").write_bytes(b"stale-pyc-different-bytes")
            res_b = subprocess.run(
                ["bash", str(fake_repo / "scripts" / "package-release.sh"), str(out_b)],
                env=env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_b.returncode, 0, msg=res_b.stderr)
            self.assertEqual(out_a.read_bytes(), out_b.read_bytes())

            listing = subprocess.run(
                ["tar", "-tzf", str(out_a)],
                check=True,
                text=True,
                capture_output=True,
            ).stdout
            self.assertNotIn("__pycache__", listing)
            self.assertNotIn(".pyc", listing)
            self.assertNotIn(".pyo", listing)

            extract_dir = root / "extract"
            extract_dir.mkdir()
            subprocess.run(["tar", "-xzf", str(out_a), "-C", str(extract_dir)], check=True)
            manifest = (extract_dir / "rustauto-0.4.0-linux-x86_64" / "MANIFEST.sha256").read_text(
                encoding="utf-8"
            )
            self.assertNotIn("__pycache__", manifest)
            self.assertNotIn(".pyc", manifest)
            self.assertNotIn(".pyo", manifest)

    def test_package_release_prefers_release_rustauto_targets_and_release_cargo_fallback(self) -> None:
        pkg_script_text = PACKAGE_RELEASE.read_text(encoding="utf-8")
        self.assertIn('${ROOT_DIR}/target/release/rustauto-targets', pkg_script_text)
        self.assertIn('run --offline --release', pkg_script_text)

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            fake_repo = root / "repo"
            fake_repo.mkdir()
            for name in (
                "targets",
                "patches",
                "cmake",
                "bsp",
                "qualification",
                "scripts",
                "tests",
                "crates",
                "Cargo.toml",
                "Cargo.lock",
            ):
                (fake_repo / name).symlink_to(ROOT_DIR / name)

            for tgt in NOSTD_TARGETS:
                tgt_dir = fake_repo / "build" / "sysroot" / tgt
                tgt_dir.mkdir(parents=True)
                for lib in ("libcore.rlib", "libcompiler_builtins.rlib", "liballoc.rlib"):
                    (tgt_dir / lib).write_bytes(f"{tgt}:{lib}\n".encode() * 32)

            # 1. When target/release/rustauto-targets exists, execute it directly without calling cargo.
            rt_log = root / "rustauto_targets.log"
            rt_bin = fake_repo / "target" / "release" / "rustauto-targets"
            _make_executable(
                rt_bin,
                f'#!/usr/bin/env bash\nprintf "%s\\n" "$*" >> "{rt_log}"\nexit 0\n',
            )
            env_direct = os.environ.copy()
            env_direct["SOURCE_DATE_EPOCH"] = "1735689600"
            env_direct["RUSTAUTO_VERSION"] = "0.4.0"
            env_direct["RUSTAUTO_JOBS"] = "2"
            env_direct["CARGO"] = "/nonexistent/cargo-must-not-run"

            out_direct = root / "direct.tar.gz"
            res_direct = subprocess.run(
                ["bash", str(fake_repo / "scripts" / "package-release.sh"), str(out_direct)],
                env=env_direct,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_direct.returncode, 0, msg=res_direct.stderr)
            self.assertTrue(rt_log.is_file())
            self.assertIn(f"check --root {fake_repo}", rt_log.read_text(encoding="utf-8"))

            # 2. When target/release/rustauto-targets is absent, fall back to cargo run --offline --release.
            rt_bin.unlink()
            cargo_log = root / "cargo_fallback.log"
            fake_cargo = root / "fake-cargo"
            _make_executable(
                fake_cargo,
                f'#!/usr/bin/env bash\nprintf "%s\\n" "$*" >> "{cargo_log}"\nexit 0\n',
            )
            env_fallback = env_direct.copy()
            env_fallback["CARGO"] = str(fake_cargo)

            out_fallback = root / "fallback.tar.gz"
            res_fallback = subprocess.run(
                ["bash", str(fake_repo / "scripts" / "package-release.sh"), str(out_fallback)],
                env=env_fallback,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_fallback.returncode, 0, msg=res_fallback.stderr)
            cargo_args = cargo_log.read_text(encoding="utf-8")
            self.assertIn("run --offline --release", cargo_args)
            self.assertIn("-p rustauto-targets --bin rustauto-targets -- check --root", cargo_args)

    def test_package_release_reuses_staged_build_toolchain_and_falls_back(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            fake_repo = root / "repo"
            fake_repo.mkdir()
            for name in (
                "targets",
                "patches",
                "cmake",
                "bsp",
                "qualification",
                "crates",
                "examples",
                "docs",
                "tests",
                "Cargo.toml",
                "Cargo.lock",
            ):
                (fake_repo / name).symlink_to(ROOT_DIR / name)

            # Copy scripts/ so we can substitute install-toolchain.sh with a sentinel tracker.
            scripts_dir = fake_repo / "scripts"
            scripts_dir.mkdir()
            for script in (ROOT_DIR / "scripts").iterdir():
                if script.name == "install-toolchain.sh":
                    continue
                (scripts_dir / script.name).symlink_to(script)

            install_log = root / "install_toolchain.log"
            sentinel_install = scripts_dir / "install-toolchain.sh"
            _make_executable(
                sentinel_install,
                "#!/usr/bin/env bash\n"
                f'printf "%s\\n" "$*" >> "{install_log}"\n'
                'prefix=""\n'
                'while (( $# > 0 )); do\n'
                '  if [[ "$1" == "--prefix" ]]; then prefix="$2"; shift 2; else shift; fi\n'
                'done\n'
                f'cp -a "{fake_repo}/build/toolchain" "$prefix"\n'
                'rm -f "$prefix/MANIFEST.sha256" "$prefix/BUILD_METADATA.txt"\n',
            )

            # Populate nostd and std sysroots + prebuilt BSP objects.
            for tgt in NOSTD_TARGETS:
                tgt_dir = fake_repo / "build" / "sysroot" / tgt
                tgt_dir.mkdir(parents=True)
                for lib in (
                    "libcore.rlib",
                    "libcompiler_builtins.rlib",
                    "liballoc.rlib",
                    "libprofiler_builtins.rlib",
                ):
                    (tgt_dir / lib).write_bytes(f"{tgt}:{lib}\n".encode() * 16)
                if tgt.startswith("tricore-"):
                    (tgt_dir / "librustauto_tricore.rlib").write_bytes(b"tc-hal")
                else:
                    (tgt_dir / "librustauto_rh850.rlib").write_bytes(b"rh-hal")

            stage1_rustlib = fake_repo / "upstream/rust/build/x86_64-unknown-linux-gnu/stage1/lib/rustlib"
            for tgt in STD_TARGETS:
                std_lib_dir = stage1_rustlib / tgt / "lib"
                std_lib_dir.mkdir(parents=True)
                (std_lib_dir / "libstd-deadbeef.rlib").write_bytes(b"std-rlib")

            (fake_repo / "build/bsp").mkdir(parents=True, exist_ok=True)
            (fake_repo / "build/bsp/tricore_start_qemu.o").write_bytes(b"obj")
            (fake_repo / "build/bsp/rh850_start.o").write_bytes(b"obj")

            # Populate a valid staged build/toolchain passing verify_toolchain_layout + verify_helper_scripts.
            staged_tc = fake_repo / "build/toolchain"
            for tool in (*REQUIRED_ARCHIVE_TOOLS, "clang", "clang++", "lld"):
                _make_executable(staged_tc / "bin" / tool)
            (staged_tc / "lib").mkdir(parents=True, exist_ok=True)
            (staged_tc / "lib" / "libclang.so").write_bytes(b"\x7fELFmock-libclang")
            _make_executable(staged_tc / "libexec/rust-analyzer-proc-macro-srv")
            for req_src in ("core/src/lib.rs", "alloc/src/lib.rs", "std/src/lib.rs", "proc_macro/src/lib.rs"):
                p = staged_tc / "lib/rustlib/src/rust/library" / req_src
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("// src\n", encoding="utf-8")
            for helper in HELPER_SCRIPTS:
                _make_executable(staged_tc / "scripts" / helper)
            for mod in (
                "cli_util.py",
                "qemu_util.py",
                "elf32_util.py",
                "rustauto_tools/__init__.py",
                "rustauto_tools/compliance.py",
            ):
                p = staged_tc / "scripts" / mod
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("# mod\n", encoding="utf-8")
            for req_share in (
                "bsp/common/tricore_startup.inc",
                "bsp/common/rh850_startup.inc",
                "bsp/common/lsl/arch_tricore.lsl",
                "bsp/common/lsl/tc27x.lsl",
                "bsp/common/lsl/tc3xx.lsl",
                "bsp/common/lsl/tc37x.lsl",
                "bsp/common/lsl/tc39x.lsl",
                "bsp/common/lsl/tc4dx.lsl",
                "bsp/tricore-tc3xx/start.s",
                "bsp/tricore-tc3xx/memory.x",
                "bsp/tricore-tc4xx/start.s",
                "bsp/tricore-tc4xx/memory.x",
                "bsp/rh850-u2x/start.s",
                "bsp/rh850-u2x/memory.x",
                "cmake/tricore-rustauto.cmake",
                "cmake/rh850-rustauto.cmake",
                "qualification/SAFETY_MANUAL.md",
                "validation/val_fls_suite.rs",
                "validation/val_fls_panic_abort.rs",
                "validation/val_fls_stack_canary.rs",
                "validation/val_compiler_builtins.rs",
                "validation/val_core_alloc_suite.rs",
                "validation/nostd_test_harness.rs",
                "crates/rustauto-cc/Cargo.toml",
                "crates/rustauto-bmhd/Cargo.toml",
                "crates/rustauto-profile/Cargo.toml",
                "crates/rustauto-tricore/Cargo.toml",
                "crates/rustauto-rh850/Cargo.toml",
            ):
                p = staged_tc / "share/rustauto" / req_share
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("asset\n", encoding="utf-8")
            for tgt in NOSTD_TARGETS:
                lib_dir = staged_tc / "lib/rustlib" / tgt / "lib"
                lib_dir.mkdir(parents=True, exist_ok=True)
                for lib in (
                    "libcore.rlib",
                    "libcompiler_builtins.rlib",
                    "liballoc.rlib",
                    "libprofiler_builtins.rlib",
                ):
                    (lib_dir / lib).write_bytes(b"rlib")
                if tgt.startswith("tricore-"):
                    (lib_dir / "librustauto_tricore.rlib").write_bytes(b"tc-hal")
                else:
                    (lib_dir / "librustauto_rh850.rlib").write_bytes(b"rh-hal")
            for tgt in STD_TARGETS:
                lib_dir = staged_tc / "lib/rustlib" / tgt / "lib"
                lib_dir.mkdir(parents=True, exist_ok=True)
                (lib_dir / "libstd-deadbeef.rlib").write_bytes(b"std-rlib")

            # Seed stale metadata files inside build/toolchain to confirm they are stripped/refreshed.
            (staged_tc / "MANIFEST.sha256").write_text("stale-manifest\n", encoding="utf-8")
            (staged_tc / "BUILD_METADATA.txt").write_text("Version: 0.0.1-stale\n", encoding="utf-8")
            (staged_tc / "SBOM.spdx.json").write_text('{"stale": true}\n', encoding="utf-8")

            stamp_path = fake_repo / "build/stamps/install-toolchain.stamp"
            stamp_path.parent.mkdir(parents=True, exist_ok=True)
            stamp_path.write_text("", encoding="utf-8")

            rt_bin = fake_repo / "target/release/rustauto-targets"
            _make_executable(rt_bin)

            env = os.environ.copy()
            env["SOURCE_DATE_EPOCH"] = "1735689600"
            env["RUSTAUTO_VERSION"] = "0.5.0"
            env["RUSTAUTO_JOBS"] = "2"
            env["CARGO"] = "/nonexistent/cargo-must-not-run"

            # 1. Valid build/toolchain + stamp -> reused via cp -a, install-toolchain.sh NOT invoked.
            out_reused = root / "reused-full.tar.gz"
            res_reused = subprocess.run(
                [
                    "bash",
                    str(fake_repo / "scripts/package-release.sh"),
                    "--with-toolchain",
                    str(out_reused),
                ],
                env=env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_reused.returncode, 0, msg=res_reused.stderr)
            self.assertFalse(
                install_log.exists(),
                "install-toolchain.sh must not be invoked when build/toolchain and stamp are valid",
            )

            extract_dir = root / "extract_reused"
            extract_dir.mkdir()
            subprocess.run(["tar", "-xzf", str(out_reused), "-C", str(extract_dir)], check=True)
            pkg_root = extract_dir / "rustauto-0.5.0-linux-x86_64"
            subprocess.run(["sha256sum", "-c", "--quiet", "MANIFEST.sha256"], cwd=pkg_root, check=True)
            self.assertFalse(
                (pkg_root / "toolchain/MANIFEST.sha256").exists(),
                "stale MANIFEST.sha256 must not be copied into packaged toolchain/",
            )
            self.assertEqual(
                (pkg_root / "BUILD_METADATA.txt").read_bytes(),
                (pkg_root / "toolchain/BUILD_METADATA.txt").read_bytes(),
            )
            self.assertIn("Version: 0.5.0", (pkg_root / "toolchain/BUILD_METADATA.txt").read_text(encoding="utf-8"))
            self.assertEqual(
                (pkg_root / "SBOM.spdx.json").read_bytes(),
                (pkg_root / "toolchain/SBOM.spdx.json").read_bytes(),
            )
            mc_toolchain = pkg_root / "examples/cargo-multicore-demo/rust-toolchain.toml"
            self.assertTrue(mc_toolchain.is_file(), "cargo-multicore-demo must be packaged in full release archive")
            self.assertIn('channel = "rustauto-0.5.0"', mc_toolchain.read_text(encoding="utf-8"))
            self.assertFalse((pkg_root / "examples/cargo-multicore-demo/target").exists())

            # 2. Missing install-toolchain.stamp -> falls back to install-toolchain.sh --prefix.
            stamp_path.unlink()
            out_fallback = root / "fallback-full.tar.gz"
            res_fb = subprocess.run(
                [
                    "bash",
                    str(fake_repo / "scripts/package-release.sh"),
                    "--with-toolchain",
                    str(out_fallback),
                ],
                env=env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_fb.returncode, 0, msg=res_fb.stderr)
            self.assertTrue(install_log.is_file(), "install-toolchain.sh must run when stamp is missing")
            self.assertIn("--prefix ", install_log.read_text(encoding="utf-8"))

            # 3. Newer scripts/install-toolchain.sh -> falls back to install-toolchain.sh --prefix.
            install_log.unlink()
            stamp_path.write_text("", encoding="utf-8")
            stamp_ns = stamp_path.stat().st_mtime_ns
            os.utime(sentinel_install, ns=(stamp_ns + 2_000_000_000, stamp_ns + 2_000_000_000))
            out_newer = root / "newer-input-full.tar.gz"
            res_newer = subprocess.run(
                [
                    "bash",
                    str(fake_repo / "scripts/package-release.sh"),
                    "--with-toolchain",
                    str(out_newer),
                ],
                env=env,
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(res_newer.returncode, 0, msg=res_newer.stderr)
            self.assertTrue(
                install_log.is_file(),
                "install-toolchain.sh must run when a staging input is newer than the stamp",
            )
            self.assertIn("--prefix ", install_log.read_text(encoding="utf-8"))

    def test_release_common_verifies_extended_helpers_and_validation_sources(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            bin_dir = root / "bin"
            bin_dir.mkdir()
            share_dir = root / "share" / "rustauto"
            (share_dir / "targets").mkdir(parents=True)
            (share_dir / "bsp" / "tricore-tc3xx").mkdir(parents=True)
            (share_dir / "bsp" / "tricore-tc4xx").mkdir(parents=True)
            (share_dir / "bsp" / "rh850-u2x").mkdir(parents=True)
            (share_dir / "qualification").mkdir(parents=True)
            (share_dir / "validation").mkdir(parents=True)

            helpers = (
                "lsl-to-ld.py",
                "rlink-to-ld.py",
                "cargo-stack-check.sh",
                "verify-tricore-flash-elf.py",
                "clang-tidy-report.py",
                "clippy-report.py",
                "run-qkit.py",
                "verify-traceability.py",
                "test-fls-validation.py",
                "test-core-alloc.py",
                "audit-target-libs.py",
            )
            for h in helpers:
                _make_executable(bin_dir / h, "#!/usr/bin/env python3\n")
            for mod in (
                "cli_util.py",
                "qemu_util.py",
                "elf32_util.py",
                "rustauto_tools/__init__.py",
                "rustauto_tools/compliance.py",
            ):
                p = bin_dir / mod
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("# helper module\n", encoding="utf-8")

            for rel in (
                "bsp/common/tricore_startup.inc",
                "bsp/common/rh850_startup.inc",
                "bsp/common/lsl/arch_tricore.lsl",
                "bsp/common/lsl/tc27x.lsl",
                "bsp/common/lsl/tc3xx.lsl",
                "bsp/common/lsl/tc37x.lsl",
                "bsp/common/lsl/tc39x.lsl",
                "bsp/common/lsl/tc4dx.lsl",
                "bsp/tricore-tc3xx/start.s",
                "bsp/tricore-tc3xx/memory.x",
                "bsp/tricore-tc4xx/start.s",
                "bsp/tricore-tc4xx/memory.x",
                "bsp/rh850-u2x/start.s",
                "bsp/rh850-u2x/memory.x",
                "cmake/tricore-rustauto.cmake",
                "cmake/rh850-rustauto.cmake",
                "qualification/SAFETY_MANUAL.md",
                "validation/val_fls_suite.rs",
                "validation/val_fls_panic_abort.rs",
                "validation/val_fls_stack_canary.rs",
                "validation/val_compiler_builtins.rs",
                "validation/val_core_alloc_suite.rs",
                "validation/nostd_test_harness.rs",
                "crates/rustauto-cc/Cargo.toml",
                "crates/rustauto-bmhd/Cargo.toml",
                "crates/rustauto-profile/Cargo.toml",
                "crates/rustauto-tricore/Cargo.toml",
                "crates/rustauto-rh850/Cargo.toml",
            ):
                p = share_dir / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("ok\n", encoding="utf-8")

            ok = subprocess.run(
                [
                    "bash",
                    "-euo",
                    "pipefail",
                    "-c",
                    f'source "{RELEASE_COMMON}" && verify_helper_scripts "{bin_dir}" && verify_share_assets "{root}"',
                ],
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(ok.returncode, 0, msg=ok.stderr)

            (share_dir / "validation" / "val_fls_suite.rs").unlink()
            missing_val = subprocess.run(
                [
                    "bash",
                    "-euo",
                    "pipefail",
                    "-c",
                    f'source "{RELEASE_COMMON}" && verify_share_assets "{root}"',
                ],
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(missing_val.returncode, 0)

            (bin_dir / "verify-traceability.py").unlink()
            missing_helper = subprocess.run(
                [
                    "bash",
                    "-euo",
                    "pipefail",
                    "-c",
                    f'source "{RELEASE_COMMON}" && verify_helper_scripts "{bin_dir}"',
                ],
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(missing_helper.returncode, 0)


if __name__ == "__main__":
    unittest.main()
