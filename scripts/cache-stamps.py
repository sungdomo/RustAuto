#!/usr/bin/env python3
"""Record and restore content-addressed build cache stamp metadata.

Prevents fresh checkout timestamps (e.g., from actions/checkout) from
invalidating restored toolchain-cache outputs while ensuring any actual source
or compiler change triggers an incremental rebuild.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import sys
import time

MANIFEST_REL = Path("build/stamps/cache-manifest.json")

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
    "target/release/rustauto-stack-analyzer",
    "target/release/cargo-rustauto-cov",
    "target/release/cargo-rustauto-new",
    "target/release/rustauto-runner",
)
SAFETY_TOOL_CRATES = (
    "rustauto-targets",
    "rustauto-stack-analyzer",
    "cargo-rustauto-cov",
    "cargo-rustauto-new",
    "rustauto-qemu-runner",
    "rustauto-elf",
)


def _sha256_file(path: Path, cache: dict[Path, str]) -> str:
    digest = cache.get(path)
    if digest is not None:
        return digest
    h = hashlib.sha256()
    with path.open("rb") as f:
        while True:
            chunk = f.read(1 << 20)
            if not chunk:
                break
            h.update(chunk)
    digest = h.hexdigest()
    cache[path] = digest
    return digest


def _collect_files(
    root: Path,
    specs: list[tuple[str, bool]],
) -> list[Path]:
    """Collect sorted existing files from (rel_path, top_level_only) specs."""
    found: set[Path] = set()
    for rel, top_only in specs:
        target = root / rel
        if not target.exists():
            continue
        if target.is_file():
            found.add(target)
        elif target.is_dir():
            if top_only:
                for entry in target.iterdir():
                    if entry.is_file():
                        found.add(entry)
            else:
                for dirpath, _dirnames, filenames in os.walk(target):
                    dp = Path(dirpath)
                    for name in filenames:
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


def _group_specs(root: Path) -> list[dict]:
    """Return ordered dependency groups matching mk/common.mk and mk/build.mk."""
    safety_inputs: list[tuple[str, bool]] = [
        ("Cargo.toml", False),
        ("Cargo.lock", False),
    ]
    for crate in SAFETY_TOOL_CRATES:
        safety_inputs.append((f"crates/{crate}/Cargo.toml", False))
        safety_inputs.append((f"crates/{crate}/src", False))

    return [
        {
            "name": "sysroot-core",
            "deps": [],
            "repo_inputs": [(RUSTC_STAGE1_REL, False)],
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
                (RUSTC_STAGE1_REL, False),
            ],
            "optional_upstream_inputs": [],
            "include_std_rlibs": True,
            "outputs": ["build/stamps/install-toolchain.stamp"],
            "output_dirs": [],
        },
    ]


def record_manifest(root: Path) -> Path:
    file_cache: dict[Path, str] = {}
    groups_data: dict[str, dict] = {}

    for spec in _group_specs(root):
        repo_files = _collect_files(root, spec["repo_inputs"])
        if spec.get("include_std_rlibs"):
            repo_files = sorted(set(repo_files) | set(_collect_std_sysroot_rlibs(root)))
        upstream_files = _collect_files(root, spec["optional_upstream_inputs"])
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


def restore_timestamps(root: Path) -> tuple[list[str], list[str]]:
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

    # Compute a base timestamp strictly >= now and >= all tracked input mtimes.
    all_specs = _group_specs(root)
    max_input_ns = time.time_ns()
    for spec in all_specs:
        files = _collect_files(root, spec["repo_inputs"] + spec["optional_upstream_inputs"])
        if spec.get("include_std_rlibs"):
            files.extend(_collect_std_sysroot_rlibs(root))
        mt = _max_mtime_ns(files)
        if mt > max_input_ns:
            max_input_ns = mt

    lld_path = root / LLD_REL
    stage1_lld_path = root / STAGE1_RUST_LLD_REL
    if lld_path.is_file():
        max_input_ns = max(max_input_ns, lld_path.stat().st_mtime_ns)

    cur_ns = max_input_ns + 1_000_000

    # Normalize STAGE1_RUST_LLD mtime if it already matches build/llvm-rustc/bin/lld.
    if (
        lld_path.is_file()
        and stage1_lld_path.is_file()
        and _sha256_file(lld_path, file_cache) == _sha256_file(stage1_lld_path, file_cache)
    ):
        os.utime(stage1_lld_path, ns=(cur_ns, cur_ns))
        cur_ns += 1_000_000

    for spec in all_specs:
        name = spec["name"]
        rec = recorded_groups.get(name)
        deps_ok = all(group_valid.get(dep, False) for dep in spec["deps"])
        if rec is None or not deps_ok:
            group_valid[name] = False
            mismatched.append(name)
            continue

        repo_files = _collect_files(root, spec["repo_inputs"])
        if spec.get("include_std_rlibs"):
            repo_files = sorted(set(repo_files) | set(_collect_std_sysroot_rlibs(root)))
        cur_repo_digest = _digest_files(root, repo_files, file_cache)
        if cur_repo_digest != rec.get("repo_digest"):
            group_valid[name] = False
            mismatched.append(name)
            continue

        upstream_files = _collect_files(root, spec["optional_upstream_inputs"])
        if upstream_files:
            rec_up = rec.get("upstream_digest")
            if rec_up is None or _digest_files(root, upstream_files, file_cache) != rec_up:
                group_valid[name] = False
                mismatched.append(name)
                continue

        # Verify every expected explicit output exists before refreshing timestamps.
        output_paths = [root / rel for rel in spec["outputs"]]
        if not all(p.is_file() for p in output_paths):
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


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "command",
        choices=("record", "restore"),
        help="Record input digests before cache save, or restore output/stamp mtimes after cache restore.",
    )
    parser.add_argument(
        "--root",
        type=Path,
        default=Path(__file__).resolve().parent.parent,
        help="Repository root directory (default: parent of scripts/).",
    )
    args = parser.parse_args(argv)
    root = args.root.resolve()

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
