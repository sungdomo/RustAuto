#!/usr/bin/env python3
"""Record and restore content-addressed build cache stamp metadata.

Prevents fresh checkout timestamps (e.g., from actions/checkout) from
invalidating restored toolchain-cache outputs while ensuring any actual source
or compiler change triggers an incremental rebuild.
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import shutil
import sys
import time

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import cli_util  # noqa: E402

MANIFEST_REL = Path("build/stamps/cache-manifest.json")

CACHE_KEY_EXTRA_INPUTS: tuple[tuple[str, bool], ...] = (
    ("mk/common.mk", False),
    ("mk/build.mk", False),
    ("scripts/cache-stamps.py", False),
)
CACHE_KEY_SKIP_DIRS: frozenset[str] = frozenset({"__pycache__", "target"})
CACHE_KEY_SKIP_SUFFIXES: tuple[str, ...] = (".pyc", ".pyo")

SYSROOT_TARGETS = (
    "tricore-tc162-unknown-none-eabi",
    "tricore-tc18-unknown-none-eabi",
    "rh850-g3m-unknown-none-eabi",
    "rh850-g4mh-unknown-none-eabi",
    "rh850-g3m-unknown-none-ccrh",
    "rh850-g4mh-unknown-none-ccrh",
)
TRICORE_TARGETS = (
    "tricore-tc162-unknown-none-eabi",
    "tricore-tc18-unknown-none-eabi",
)
RH850_TARGETS = (
    "rh850-g3m-unknown-none-eabi",
    "rh850-g4mh-unknown-none-eabi",
    "rh850-g3m-unknown-none-ccrh",
    "rh850-g4mh-unknown-none-ccrh",
)
STD_SYSROOT_TARGETS = (
    "tricore-tc162-unknown-rustauto-eabi",
    "tricore-tc18-unknown-rustauto-eabi",
    "rh850-g3m-unknown-rustauto-eabi",
    "rh850-g4mh-unknown-rustauto-eabi",
)

RUSTC_STAGE1_REL = "upstream/rust/build/x86_64-unknown-linux-gnu/stage1/bin/rustc"
STAGE1_RUST_LLD_REL = (
    "upstream/rust/build/x86_64-unknown-linux-gnu/stage1/lib/rustlib/"
    "x86_64-unknown-linux-gnu/bin/rust-lld"
)
LLD_REL = "build/llvm-rustc/bin/lld"
C_RUNTIME_TOOLS = (
    "build/llvm-rustc/bin/clang",
    "build/llvm-rustc/bin/clang++",
    "build/llvm-rustc/bin/llvm-mc",
    "build/llvm-rustc/bin/llvm-ar",
)
SAFETY_TOOL_BINS = (
    "target/release/rustauto-targets",
    "target/release/rustauto-safety-check",
    "target/release/rustauto-self-test",
    "target/release/rustauto-up",
    "target/release/rustauto-stack-analyzer",
    "target/release/cargo-rustauto-cov",
    "target/release/cargo-rustauto-new",
    "target/release/rustauto-runner",
    "target/release/rustauto-image",
    "target/release/rustauto-size",
    "target/release/rustauto-prof",
    "target/release/rustauto-a2l",
)
SAFETY_TOOL_CRATES = (
    "rustauto-targets",
    "rustauto-stack-analyzer",
    "cargo-rustauto-cov",
    "cargo-rustauto-new",
    "rustauto-qemu-runner",
    "rustauto-image",
    "rustauto-size",
    "rustauto-prof",
    "rustauto-a2l",
    "rustauto-elf",
    "rustauto-bmhd",
    "rustauto-capture",
)


def _default_workers() -> int:
    return min(16, max(1, os.cpu_count() or 4))


_sha256_file_uncached = cli_util.sha256_file


def _sha256_file(path: Path, cache: dict[Path, str]) -> str:
    resolved = path.resolve()
    digest = cache.get(resolved)
    if digest is not None:
        return digest
    digest = _sha256_file_uncached(resolved)
    cache[resolved] = digest
    return digest


def _prefetch_sha256(
    paths: list[Path],
    cache: dict[Path, str],
    workers: int | None = None,
) -> None:
    max_workers = _default_workers() if workers is None else max(1, workers)
    unique_resolved: list[Path] = []
    seen: set[Path] = set()
    for path in paths:
        try:
            resolved = path.resolve()
        except OSError:
            continue
        if resolved not in cache and resolved not in seen and resolved.is_file():
            seen.add(resolved)
            unique_resolved.append(resolved)
    if not unique_resolved:
        return
    if max_workers <= 1 or len(unique_resolved) == 1:
        for resolved in unique_resolved:
            cache[resolved] = _sha256_file_uncached(resolved)
        return
    with ThreadPoolExecutor(max_workers=min(max_workers, len(unique_resolved))) as pool:
        futures = [
            (resolved, pool.submit(_sha256_file_uncached, resolved))
            for resolved in unique_resolved
        ]
        for resolved, fut in futures:
            cache[resolved] = fut.result()


def _collect_files(
    root: Path,
    specs: list[tuple[str, bool]],
    *,
    skip_dirs: frozenset[str] = frozenset(),
    skip_suffixes: tuple[str, ...] = (),
) -> list[Path]:
    """Collect sorted existing files from (rel_path, top_level_only) specs."""
    found: set[Path] = set()
    for rel, top_only in specs:
        target = root / rel
        if not target.exists():
            continue
        if target.is_file():
            if not skip_suffixes or not target.name.endswith(skip_suffixes):
                found.add(target)
        elif target.is_dir():
            if top_only:
                for entry in target.iterdir():
                    if entry.is_file() and (
                        not skip_suffixes or not entry.name.endswith(skip_suffixes)
                    ):
                        found.add(entry)
            else:
                for dirpath, dirnames, filenames in os.walk(target):
                    if skip_dirs:
                        dirnames[:] = [d for d in dirnames if d not in skip_dirs]
                    dp = Path(dirpath)
                    for name in filenames:
                        if skip_suffixes and name.endswith(skip_suffixes):
                            continue
                        p = dp / name
                        if p.is_file():
                            found.add(p)
    return sorted(found)


def _collect_std_sysroot_rlibs(root: Path) -> list[Path]:
    base = root / "upstream/rust/build/x86_64-unknown-linux-gnu/stage1/lib/rustlib"
    found: list[Path] = []
    for tgt in STD_SYSROOT_TARGETS:
        lib_dir = base / tgt / "lib"
        if lib_dir.is_dir():
            found.extend(sorted(p for p in lib_dir.glob("*.rlib") if p.is_file()))
    return found


def _digest_files(root: Path, files: list[Path], cache: dict[Path, str]) -> str:
    h = hashlib.sha256()
    for path in files:
        rel = path.relative_to(root).as_posix()
        h.update(rel.encode("utf-8"))
        h.update(b"\0")
        h.update(_sha256_file(path, cache).encode("ascii"))
        h.update(b"\n")
    return h.hexdigest()


def _max_mtime_ns(files: list[Path]) -> int:
    latest = 0
    for p in files:
        try:
            mt = p.stat().st_mtime_ns
            if mt > latest:
                latest = mt
        except OSError:
            pass
    return latest


def _group_specs() -> list[dict]:
    """Return ordered dependency groups matching mk/common.mk and mk/build.mk."""
    safety_inputs: list[tuple[str, bool]] = [
        ("Cargo.toml", False),
        ("Cargo.lock", False),
        ("mk/common.mk", False),
        ("mk/build.mk", False),
        ("bsp/common/ld/targets.json", False),
        ("bsp/rh850-u2x/memory.x", False),
    ]
    for crate in SAFETY_TOOL_CRATES:
        safety_inputs.append((f"crates/{crate}/Cargo.toml", False))
        safety_inputs.append((f"crates/{crate}/src", False))

    return [
        {
            "name": "sysroot-core",
            "deps": [],
            "repo_inputs": [
                (RUSTC_STAGE1_REL, False),
                ("mk/common.mk", False),
                ("mk/build.mk", False),
            ],
            "optional_upstream_inputs": [("upstream/rust/library/core/src", False)],
            "outputs": [f"build/sysroot/{t}/libcore.rlib" for t in SYSROOT_TARGETS],
            "output_dirs": [],
        },
        {
            "name": "sysroot-cb",
            "deps": ["sysroot-core"],
            "repo_inputs": [(RUSTC_STAGE1_REL, False)],
            "optional_upstream_inputs": [
                ("upstream/rust/library/compiler-builtins/compiler-builtins/src", False)
            ],
            "outputs": [f"build/sysroot/{t}/libcompiler_builtins.rlib" for t in SYSROOT_TARGETS],
            "output_dirs": [],
        },
        {
            "name": "sysroot-alloc",
            "deps": ["sysroot-core", "sysroot-cb"],
            "repo_inputs": [(RUSTC_STAGE1_REL, False)],
            "optional_upstream_inputs": [("upstream/rust/library/alloc/src", False)],
            "outputs": [f"build/sysroot/{t}/liballoc.rlib" for t in SYSROOT_TARGETS],
            "output_dirs": [],
        },
        {
            "name": "sysroot-prof",
            "deps": ["sysroot-core", "sysroot-cb"],
            "repo_inputs": [
                (RUSTC_STAGE1_REL, False),
                ("crates/rustauto-profiler-builtins/src", False),
            ],
            "optional_upstream_inputs": [],
            "outputs": [f"build/sysroot/{t}/libprofiler_builtins.rlib" for t in SYSROOT_TARGETS],
            "output_dirs": [],
        },
        {
            "name": "sysroot-stamp",
            "deps": ["sysroot-core", "sysroot-cb", "sysroot-alloc", "sysroot-prof"],
            "repo_inputs": [],
            "optional_upstream_inputs": [],
            "outputs": ["build/stamps/sysroot.stamp"],
            "output_dirs": [],
        },
        {
            "name": "atomic64",
            "deps": ["sysroot-core", "sysroot-cb"],
            "repo_inputs": [
                (RUSTC_STAGE1_REL, False),
                ("crates/rustauto-atomic64/src", False),
            ],
            "optional_upstream_inputs": [],
            "outputs": [f"build/sysroot/{t}/librustauto_atomic64.rlib" for t in SYSROOT_TARGETS]
            + ["build/stamps/atomic64.stamp"],
            "output_dirs": [],
        },
        {
            "name": "rh850-hal",
            "deps": ["sysroot-core", "sysroot-cb"],
            "repo_inputs": [
                (RUSTC_STAGE1_REL, False),
                ("crates/rustauto-rh850/src", False),
            ],
            "optional_upstream_inputs": [],
            "outputs": [f"build/sysroot/{t}/librustauto_rh850.rlib" for t in RH850_TARGETS]
            + ["build/stamps/rh850-hal.stamp"],
            "output_dirs": [],
        },
        {
            "name": "tricore-hal",
            "deps": ["sysroot-core", "sysroot-cb"],
            "repo_inputs": [
                (RUSTC_STAGE1_REL, False),
                ("crates/rustauto-tricore/src", False),
            ],
            "optional_upstream_inputs": [],
            "outputs": [f"build/sysroot/{t}/librustauto_tricore.rlib" for t in TRICORE_TARGETS]
            + ["build/stamps/tricore-hal.stamp"],
            "output_dirs": [],
        },
        {
            "name": "c-runtime",
            "deps": [],
            "repo_inputs": [
                ("scripts/build-c-runtime.py", False),
                ("runtime/c", False),
                ("bsp/common", False),
                ("mk/common.mk", False),
                ("mk/build.mk", False),
            ]
            + [(tool, False) for tool in C_RUNTIME_TOOLS],
            "optional_upstream_inputs": [
                ("upstream/llvm-project/compiler-rt/lib/builtins", True)
            ],
            "outputs": ["build/stamps/c-runtime.stamp"],
            "output_dirs": [
                "build/c-runtime",
                "build/llvm-rustc/lib/clang-runtimes",
                "build/llvm-rustc/lib/clang/22/lib",
            ],
        },
        {
            "name": "safety-tools",
            "deps": [],
            "repo_inputs": safety_inputs,
            "optional_upstream_inputs": [],
            "outputs": list(SAFETY_TOOL_BINS) + ["build/stamps/safety-tools.stamp"],
            "output_dirs": [],
        },
        {
            "name": "install-toolchain",
            "deps": [
                "safety-tools",
                "sysroot-stamp",
                "atomic64",
                "rh850-hal",
                "tricore-hal",
                "c-runtime",
            ],
            "repo_inputs": [
                ("scripts/install-toolchain.sh", False),
                ("scripts/generate-sbom.py", False),
                ("scripts/lsl-to-ld.py", False),
                ("scripts/rlink-to-ld.py", False),
                ("scripts/cargo-stack-check.sh", False),
                ("scripts/verify-tricore-flash-elf.py", False),
                ("scripts/clang-tidy-report.py", False),
                ("scripts/clippy-report.py", False),
                ("scripts/run-qkit.py", False),
                ("scripts/verify-traceability.py", False),
                ("scripts/test-fls-validation.py", False),
                ("scripts/test-core-alloc.py", False),
                ("scripts/audit-target-libs.py", False),
                ("scripts/cli_util.py", False),
                ("scripts/qemu_util.py", False),
                ("scripts/elf32_util.py", False),
                ("scripts/rustauto_tools/__init__.py", False),
                ("scripts/rustauto_tools/compliance.py", False),
                ("tests/validation/val_fls_suite.rs", False),
                ("tests/validation/val_fls_panic_abort.rs", False),
                ("tests/validation/val_fls_stack_canary.rs", False),
                ("tests/validation/val_compiler_builtins.rs", False),
                ("tests/validation/val_core_alloc_suite.rs", False),
                ("tests/validation/nostd_test_harness.rs", False),
                ("mk/common.mk", False),
                ("mk/build.mk", False),
                ("bsp", False),
                ("cmake", False),
                ("qualification", False),
                ("crates/rustauto-cc", False),
                ("crates/rustauto-bmhd", False),
                ("crates/rustauto-profile", False),
                ("crates/rustauto-tricore", False),
                ("crates/rustauto-rh850", False),
                (RUSTC_STAGE1_REL, False),
            ],
            "optional_upstream_inputs": [],
            "include_std_rlibs": True,
            "outputs": ["build/stamps/install-toolchain.stamp"],
            "output_dirs": [],
        },
    ]


def _collect_group_files(
    root: Path,
    specs: list[dict],
) -> list[tuple[dict, list[Path], list[Path]]]:
    collected: list[tuple[dict, list[Path], list[Path]]] = []
    for spec in specs:
        repo_files = _collect_files(
            root,
            spec["repo_inputs"],
            skip_dirs=CACHE_KEY_SKIP_DIRS,
            skip_suffixes=CACHE_KEY_SKIP_SUFFIXES,
        )
        if spec.get("include_std_rlibs"):
            repo_files = sorted(set(repo_files) | set(_collect_std_sysroot_rlibs(root)))
        upstream_files = _collect_files(
            root,
            spec["optional_upstream_inputs"],
            skip_dirs=CACHE_KEY_SKIP_DIRS,
            skip_suffixes=CACHE_KEY_SKIP_SUFFIXES,
        )
        collected.append((spec, repo_files, upstream_files))
    return collected


def record_manifest(root: Path, *, workers: int | None = None) -> Path:
    file_cache: dict[Path, str] = {}
    groups_data: dict[str, dict] = {}

    collected_groups = _collect_group_files(root, _group_specs())
    all_paths: list[Path] = []
    for _spec, repo_files, upstream_files in collected_groups:
        all_paths.extend(repo_files)
        all_paths.extend(upstream_files)
    _prefetch_sha256(all_paths, file_cache, workers=workers)

    for spec, repo_files, upstream_files in collected_groups:
        groups_data[spec["name"]] = {
            "repo_digest": _digest_files(root, repo_files, file_cache),
            "repo_file_count": len(repo_files),
            "upstream_digest": _digest_files(root, upstream_files, file_cache)
            if upstream_files
            else None,
            "upstream_file_count": len(upstream_files),
        }

    manifest = {
        "version": 1,
        "groups": groups_data,
    }
    manifest_path = root / MANIFEST_REL
    manifest_path.parent.mkdir(parents=True, exist_ok=True)
    tmp_path = manifest_path.with_name(f".{manifest_path.name}.tmp.{os.getpid()}")
    tmp_path.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    os.replace(tmp_path, manifest_path)
    return manifest_path


def _touch_paths(paths: list[Path], ts_ns: int) -> int:
    touched = 0
    for p in paths:
        if p.exists() and not p.is_symlink():
            os.utime(p, ns=(ts_ns, ts_ns))
            touched += 1
    return touched


def _invalidate_group(root: Path, spec: dict) -> None:
    for rel in spec["outputs"]:
        (root / rel).unlink(missing_ok=True)
    if spec["name"] == "install-toolchain":
        shutil.rmtree(root / "build/toolchain", ignore_errors=True)


def restore_timestamps(
    root: Path,
    *,
    workers: int | None = None,
) -> tuple[list[str], list[str]]:
    manifest_path = root / MANIFEST_REL
    if not manifest_path.is_file():
        raise FileNotFoundError(
            f"Missing cache digest manifest: {manifest_path} "
            "(ensure toolchain-cache save ran scripts/cache-stamps.py record)"
        )

    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    recorded_groups = manifest.get("groups", {})
    file_cache: dict[Path, str] = {}
    group_valid: dict[str, bool] = {}
    matched: list[str] = []
    mismatched: list[str] = []

    # Collect group files once and compute a base timestamp >= now and >= all tracked input mtimes.
    collected_groups = _collect_group_files(root, _group_specs())
    max_input_ns = time.time_ns()
    all_paths: list[Path] = []
    for spec, repo_files, upstream_files in collected_groups:
        mt = max(_max_mtime_ns(repo_files), _max_mtime_ns(upstream_files))
        if mt > max_input_ns:
            max_input_ns = mt
        rec = recorded_groups.get(spec["name"])
        if rec is not None:
            all_paths.extend(repo_files)
            if upstream_files and rec.get("upstream_digest") is not None:
                all_paths.extend(upstream_files)

    lld_path = root / LLD_REL
    stage1_lld_path = root / STAGE1_RUST_LLD_REL
    if lld_path.is_file():
        max_input_ns = max(max_input_ns, lld_path.stat().st_mtime_ns)
        if stage1_lld_path.is_file():
            all_paths.append(lld_path)
            all_paths.append(stage1_lld_path)

    _prefetch_sha256(all_paths, file_cache, workers=workers)

    cur_ns = max_input_ns + 1_000_000

    # Normalize STAGE1_RUST_LLD mtime if it already matches build/llvm-rustc/bin/lld.
    if (
        lld_path.is_file()
        and stage1_lld_path.is_file()
        and _sha256_file(lld_path, file_cache) == _sha256_file(stage1_lld_path, file_cache)
    ):
        os.utime(stage1_lld_path, ns=(cur_ns, cur_ns))
        cur_ns += 1_000_000

    for spec, repo_files, upstream_files in collected_groups:
        name = spec["name"]
        rec = recorded_groups.get(name)
        deps_ok = all(group_valid.get(dep, False) for dep in spec["deps"])
        if rec is None or not deps_ok:
            _invalidate_group(root, spec)
            group_valid[name] = False
            mismatched.append(name)
            continue

        cur_repo_digest = _digest_files(root, repo_files, file_cache)
        if cur_repo_digest != rec.get("repo_digest"):
            _invalidate_group(root, spec)
            group_valid[name] = False
            mismatched.append(name)
            continue

        if upstream_files:
            rec_up = rec.get("upstream_digest")
            if rec_up is None or _digest_files(root, upstream_files, file_cache) != rec_up:
                _invalidate_group(root, spec)
                group_valid[name] = False
                mismatched.append(name)
                continue

        # Verify every expected explicit output exists before refreshing timestamps.
        output_paths = [root / rel for rel in spec["outputs"]]
        if not all(p.is_file() for p in output_paths):
            _invalidate_group(root, spec)
            group_valid[name] = False
            mismatched.append(name)
            continue

        dir_files: list[Path] = []
        for rel_dir in spec["output_dirs"]:
            d = root / rel_dir
            if d.is_dir():
                for dirpath, _dirnames, filenames in os.walk(d):
                    dp = Path(dirpath)
                    for fname in filenames:
                        dir_files.append(dp / fname)

        # Touch non-stamp outputs first, then stamps with a slightly newer mtime.
        stamp_paths = [p for p in output_paths if p.suffix == ".stamp"]
        artifact_paths = [p for p in output_paths if p.suffix != ".stamp"] + dir_files
        if artifact_paths:
            _touch_paths(artifact_paths, cur_ns)
            cur_ns += 1_000_000
        if stamp_paths:
            _touch_paths(stamp_paths, cur_ns)
            cur_ns += 1_000_000

        group_valid[name] = True
        matched.append(name)

    return matched, mismatched


def compute_cache_key_digest(
    root: Path,
    compiler_key: str,
    *,
    workers: int | None = None,
) -> str:
    """Compute a deterministic SHA-256 content digest for toolchain-cache keying.

    Combines `compiler_key` (which content-addresses LLVM 22, stage-1 rustc, and
    bundled upstream sources) with all repository-tracked inputs from
    `_group_specs()` plus core build definitions.
    """
    repo_specs: list[tuple[str, bool]] = list(CACHE_KEY_EXTRA_INPUTS)
    for spec in _group_specs():
        for rel, top_only in spec["repo_inputs"]:
            if rel.startswith(("build/", "upstream/")):
                continue
            repo_specs.append((rel, top_only))

    repo_files = _collect_files(
        root,
        repo_specs,
        skip_dirs=CACHE_KEY_SKIP_DIRS,
        skip_suffixes=CACHE_KEY_SKIP_SUFFIXES,
    )
    file_cache: dict[Path, str] = {}
    _prefetch_sha256(repo_files, file_cache, workers=workers)

    h = hashlib.sha256()
    h.update(b"compiler_key\0")
    h.update(compiler_key.encode("utf-8"))
    h.update(b"\n")
    for path in repo_files:
        rel = path.relative_to(root).as_posix()
        h.update(rel.encode("utf-8"))
        h.update(b"\0")
        h.update(_sha256_file(path, file_cache).encode("ascii"))
        h.update(b"\n")
    return h.hexdigest()


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "command",
        choices=("record", "restore", "key"),
        help=(
            "Record input digests before cache save, restore output/stamp mtimes "
            "after cache restore, or compute the content-addressed cache key digest."
        ),
    )
    parser.add_argument(
        "--root",
        type=Path,
        default=Path(__file__).resolve().parent.parent,
        help="Repository root directory (default: parent of scripts/).",
    )
    parser.add_argument(
        "--compiler-key",
        default="",
        help="Compiler cache key prefix to fold into the toolchain cache key digest (required for 'key').",
    )
    args = parser.parse_args(argv)
    root = args.root.resolve()

    if args.command == "key":
        if not args.compiler_key:
            print("ERROR: --compiler-key is required for 'key'", file=sys.stderr)
            return 2
        print(compute_cache_key_digest(root, args.compiler_key))
        return 0

    if args.command == "record":
        manifest_path = record_manifest(root)
        print(f"[cache-stamps] Recorded input digests to {manifest_path.relative_to(root)}")
        return 0

    try:
        matched, mismatched = restore_timestamps(root)
    except FileNotFoundError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    print(
        f"[cache-stamps] Restored timestamps for {len(matched)}/{len(matched) + len(mismatched)} "
        f"groups (matched: {', '.join(matched) or 'none'}"
        + (f"; invalidated: {', '.join(mismatched)}" if mismatched else "")
        + ")"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
