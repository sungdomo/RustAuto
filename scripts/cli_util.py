"""Shared standard-library CLI preflight, tool resolution, and error helpers.

Provides executable preflight checks, lazy llvm-dwarfdump resolution, and
consistent stderr error reporting so developer scripts fail fast with
actionable recovery hints instead of raw Python tracebacks.
"""

from __future__ import annotations

import argparse
from collections.abc import Callable, Iterable, Mapping, MutableMapping, Sequence
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
from typing import Any, Literal, NoReturn, overload


SAFETY_ENV_VARS: tuple[str, ...] = (
    "RUSTAUTO_SAFETY_PROFILE",
    "RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS",
    "RUSTAUTO_ACK_HOST_ONLY_TARGET",
    "RUSTAUTO_AUDIT_MANIFEST",
    "RUSTAUTO_AUDIT_MANIFEST_DIR",
    "RUSTAUTO_AUDIT_CACHE",
)


def default_jobs(cap: int = 8) -> int:
    """Return a bounded default worker count for parallel subprocess pools."""
    return min(cap, os.cpu_count() or 4)


def positive_int(value: str) -> int:
    """Argparse type validator accepting strictly positive integers (>= 1)."""
    try:
        parsed = int(value)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(f"invalid positive integer: {value!r}") from exc
    if parsed < 1:
        raise argparse.ArgumentTypeError(f"must be a positive integer (>= 1), got {parsed}")
    return parsed


@dataclass(frozen=True)
class ToolSpec:
    """Required executable and actionable recovery hint when missing."""

    name: str
    path: str | Path
    hint: str


def die(message: str, code: int = 1) -> NoReturn:
    """Print an error message to stderr and exit with a non-zero status."""
    print(f"ERROR: {message}", file=sys.stderr)
    raise SystemExit(code)


def _is_explicit_path(tool: str | Path) -> bool:
    raw = os.fspath(tool)
    if os.sep in raw:
        return True
    if os.altsep is not None and os.altsep in raw:
        return True
    return False


def resolve_tool(tool: str | Path, *, root: Path | None = None) -> str | None:
    """Return an executable path for ``tool`` or ``None`` if unavailable.

    Explicit paths (containing a directory separator) are checked directly as
    executable files, resolving relative paths against ``root`` when given.
    Bare command names are looked up on ``PATH`` via ``shutil.which``.
    """
    raw = os.fspath(tool)
    if not raw:
        return None
    if _is_explicit_path(raw):
        candidate = Path(raw)
        if not candidate.is_absolute() and root is not None:
            candidate = root / candidate
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return str(candidate)
        return None
    return shutil.which(raw)


def find_tool(
    override: str | Path | None,
    default_path: str | Path,
    name: str,
    *,
    root: Path | None = None,
) -> str | None:
    """Resolve an executable from an explicit override, a default path, or ``PATH``."""
    if override:
        return resolve_tool(override, root=root)
    resolved_default = resolve_tool(default_path, root=root)
    if resolved_default is not None:
        return resolved_default
    return resolve_tool(name, root=root)


def run_checked(
    cmd: Sequence[str | os.PathLike[str]],
    *,
    cwd: str | os.PathLike[str] | None = None,
    allow_fail: bool = False,
) -> subprocess.CompletedProcess[str]:
    """Run a command capturing text output, raising ``RuntimeError`` on failure unless allowed."""
    cmd_strs = [os.fspath(part) for part in cmd]
    proc = subprocess.run(cmd_strs, cwd=cwd, text=True, capture_output=True)
    if proc.returncode != 0 and not allow_fail:
        raise RuntimeError(
            f"Command failed ({proc.returncode}): {' '.join(cmd_strs)}\n"
            f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )
    return proc


def find_missing_tools(
    specs: Sequence[ToolSpec],
    *,
    root: Path | None = None,
) -> list[ToolSpec]:
    """Return all ``ToolSpec`` entries that are missing or not executable."""
    missing: list[ToolSpec] = []
    for spec in specs:
        if resolve_tool(spec.path, root=root) is None:
            missing.append(spec)
    return missing


def require_tools(
    specs: Sequence[ToolSpec],
    *,
    root: Path | None = None,
) -> None:
    """Verify all required tools exist and are executable, or exit non-zero."""
    missing = find_missing_tools(specs, root=root)
    if not missing:
        return
    lines = ["Missing required tool(s):"]
    for spec in missing:
        lines.append(f"  - {spec.name}: {os.fspath(spec.path)}")
        if spec.hint:
            lines.append(f"    Recovery: {spec.hint}")
    print("\n".join(lines), file=sys.stderr)
    raise SystemExit(1)


def resolve_dwarfdump(env_var: str = "LLVM_DWARFDUMP") -> str:
    """Lazily resolve ``llvm-dwarfdump`` without spawning subprocesses.

    Honors ``env_var`` when set and non-empty; otherwise prefers
    ``llvm-dwarfdump-22`` on ``PATH`` and falls back to ``llvm-dwarfdump``.
    """
    override = os.environ.get(env_var, "").strip()
    if override:
        return override
    if shutil.which("llvm-dwarfdump-22") is not None:
        return "llvm-dwarfdump-22"
    return "llvm-dwarfdump"


@overload
def find_rustc(
    root_dir: Path,
    prefix: Path | None = None,
    *,
    prefer_stage1: bool = False,
    strict_prefix: bool = False,
    required: Literal[True] = True,
) -> Path: ...


@overload
def find_rustc(
    root_dir: Path,
    prefix: Path | None = None,
    *,
    prefer_stage1: bool = False,
    strict_prefix: bool = False,
    required: Literal[False],
) -> Path | None: ...


@overload
def find_rustc(
    root_dir: Path,
    prefix: Path | None = None,
    *,
    prefer_stage1: bool = False,
    strict_prefix: bool = False,
    required: bool = True,
) -> Path | None: ...


def find_rustc(
    root_dir: Path,
    prefix: Path | None = None,
    *,
    prefer_stage1: bool = False,
    strict_prefix: bool = False,
    required: bool = True,
) -> Path | None:
    """Locate the RustAuto cross-compiling ``rustc`` binary.

    Checks ``prefix/bin/rustc`` first when ``prefix`` is provided, then
    ``build/toolchain/bin/rustc`` and the stage-1 compiler (or stage-1 first
    when ``prefer_stage1=True``). When ``strict_prefix=True`` and ``prefix`` is
    provided, only ``prefix/bin/rustc`` is accepted.
    """
    candidates: list[Path] = []
    if prefix is not None:
        candidates.append(prefix / "bin" / "rustc")
    if prefix is None or not strict_prefix:
        toolchain_bin = root_dir / "build" / "toolchain" / "bin" / "rustc"
        stage1_bin = (
            root_dir
            / "upstream"
            / "rust"
            / "build"
            / "x86_64-unknown-linux-gnu"
            / "stage1"
            / "bin"
            / "rustc"
        )
        if prefer_stage1:
            candidates.extend([stage1_bin, toolchain_bin])
        else:
            candidates.extend([toolchain_bin, stage1_bin])
    for cand in candidates:
        if cand.is_file() and os.access(cand, os.X_OK):
            return cand
    if required:
        raise RuntimeError(f"Could not locate RustAuto rustc (checked: {candidates})")
    return None


def find_host_rustc(
    *,
    purpose: str = "",
    error_message: str | None = None,
) -> str:
    """Locate the host ``rustc`` executable via ``RUSTC``, ``PATH``, or ``~/.cargo/bin/rustc``."""
    env_rustc = os.environ.get("RUSTC")
    if env_rustc and shutil.which(env_rustc):
        return env_rustc
    found = shutil.which("rustc")
    if found:
        return found
    alt = Path.home() / ".cargo" / "bin" / "rustc"
    if alt.is_file():
        return str(alt)
    if error_message is not None:
        raise RuntimeError(error_message)
    suffix = f" {purpose}" if purpose else ""
    raise RuntimeError(f"Could not locate host rustc{suffix}.")


@overload
def find_sysroot(
    root_dir: Path,
    target: str,
    prefix: Path | None = None,
    *,
    extra_rlibs: Sequence[str] = (),
    require_alloc: bool = False,
    prefer_build_sysroot: bool = False,
    strict_prefix: bool = False,
    required: Literal[True] = True,
) -> Path: ...


@overload
def find_sysroot(
    root_dir: Path,
    target: str,
    prefix: Path | None = None,
    *,
    extra_rlibs: Sequence[str] = (),
    require_alloc: bool = False,
    prefer_build_sysroot: bool = False,
    strict_prefix: bool = False,
    required: Literal[False],
) -> Path | None: ...


@overload
def find_sysroot(
    root_dir: Path,
    target: str,
    prefix: Path | None = None,
    *,
    extra_rlibs: Sequence[str] = (),
    require_alloc: bool = False,
    prefer_build_sysroot: bool = False,
    strict_prefix: bool = False,
    required: bool = True,
) -> Path | None: ...


def find_sysroot(
    root_dir: Path,
    target: str,
    prefix: Path | None = None,
    *,
    extra_rlibs: Sequence[str] = (),
    require_alloc: bool = False,
    prefer_build_sysroot: bool = False,
    strict_prefix: bool = False,
    required: bool = True,
) -> Path | None:
    """Locate the compiled RustAuto sysroot ``lib/`` directory for ``target``.

    Verifies that ``libcore.rlib``, ``libcompiler_builtins.rlib``, and any
    requested extra rlibs (such as ``liballoc.rlib``) exist in the candidate
    directory. When ``strict_prefix=True`` and ``prefix`` is provided, only
    ``prefix/lib/rustlib/<target>/lib`` is accepted.
    """
    candidates: list[Path] = []
    if prefix is not None:
        candidates.append(prefix / "lib" / "rustlib" / target / "lib")
    if prefix is None or not strict_prefix:
        toolchain_sys = root_dir / "build" / "toolchain" / "lib" / "rustlib" / target / "lib"
        build_sys = root_dir / "build" / "sysroot" / target
        if prefer_build_sysroot:
            candidates.extend([build_sys, toolchain_sys])
        else:
            candidates.extend([toolchain_sys, build_sys])

    req_rlibs: list[str] = ["libcore.rlib", "libcompiler_builtins.rlib"]
    if require_alloc and "liballoc.rlib" not in req_rlibs:
        req_rlibs.append("liballoc.rlib")
    for rlib in extra_rlibs:
        if rlib not in req_rlibs:
            req_rlibs.append(rlib)

    for cand in candidates:
        if all((cand / rlib).is_file() for rlib in req_rlibs):
            return cand
    if required:
        label = "core/alloc sysroot" if "liballoc.rlib" in req_rlibs else "sysroot"
        raise RuntimeError(f"Could not locate {label} for {target} (checked: {candidates})")
    return None


@overload
def find_binary(
    name: str,
    *,
    candidates: Sequence[str | Path] = (),
    env_var: str | None = None,
    path_names: Sequence[str] | None = None,
    post_path_candidates: Sequence[str | Path] = (),
    env_requires_which: bool = False,
    check_cargo_bin: bool = False,
    required: Literal[True] = True,
    error_message: str | None = None,
) -> Path: ...


@overload
def find_binary(
    name: str,
    *,
    candidates: Sequence[str | Path] = (),
    env_var: str | None = None,
    path_names: Sequence[str] | None = None,
    post_path_candidates: Sequence[str | Path] = (),
    env_requires_which: bool = False,
    check_cargo_bin: bool = False,
    required: Literal[False],
    error_message: str | None = None,
) -> Path | None: ...


@overload
def find_binary(
    name: str,
    *,
    candidates: Sequence[str | Path] = (),
    env_var: str | None = None,
    path_names: Sequence[str] | None = None,
    post_path_candidates: Sequence[str | Path] = (),
    env_requires_which: bool = False,
    check_cargo_bin: bool = False,
    required: bool = True,
    error_message: str | None = None,
) -> Path | None: ...


def find_binary(
    name: str,
    *,
    candidates: Sequence[str | Path] = (),
    env_var: str | None = None,
    path_names: Sequence[str] | None = None,
    post_path_candidates: Sequence[str | Path] = (),
    env_requires_which: bool = False,
    check_cargo_bin: bool = False,
    required: bool = True,
    error_message: str | None = None,
) -> Path | None:
    """Locate an executable checking optional env override, explicit paths, and ``PATH``."""
    if env_var:
        env_val = os.environ.get(env_var)
        if env_val:
            if env_requires_which:
                if shutil.which(env_val):
                    return Path(env_val)
            else:
                env_path = Path(env_val)
                if env_path.is_file():
                    return env_path

    for cand in candidates:
        p = Path(cand)
        if p.is_file() and os.access(p, os.X_OK):
            return p

    lookup_names = (name,) if path_names is None else tuple(path_names)
    for lookup in lookup_names:
        found = shutil.which(lookup)
        if found:
            return Path(found)

    for cand in post_path_candidates:
        p = Path(cand)
        if p.is_file() and os.access(p, os.X_OK):
            return p

    if check_cargo_bin:
        cargo_name = lookup_names[0] if lookup_names else name
        alt = Path.home() / ".cargo" / "bin" / cargo_name
        if alt.is_file():
            return alt

    if required:
        raise RuntimeError(error_message or f"Could not locate {name}")
    return None


def run_captured(
    cmd: Sequence[str],
    *,
    env: Mapping[str, str] | None = None,
    cwd: str | Path | None = None,
) -> subprocess.CompletedProcess[str]:
    """Run ``cmd`` capturing UTF-8 text stdout/stderr without raising on non-zero exit."""
    return subprocess.run(
        list(cmd),
        env=env,
        cwd=cwd,
        text=True,
        capture_output=True,
        check=False,
    )


def verify_dwarf(
    dwarfdump: str,
    elf_path: str | Path,
    *,
    max_output_chars: int = 300,
) -> str | None:
    """Run ``llvm-dwarfdump --verify`` on ``elf_path``; return error string or ``None``."""
    proc = run_captured([dwarfdump, "--verify", str(elf_path)])
    if proc.returncode != 0:
        detail = (proc.stdout + proc.stderr).strip()[:max_output_chars]
        return f"llvm-dwarfdump --verify failed: {detail}"
    return None


def sha256_file(path: str | Path, *, chunk_size: int = 1 << 20) -> str:
    """Compute the lowercase hex SHA-256 digest of ``path`` using 1 MiB streaming reads."""
    h = hashlib.sha256()
    with Path(path).open("rb") as f:
        while True:
            chunk = f.read(chunk_size)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def _resolve_path_key(path: str | Path) -> Path:
    return Path(path).resolve()


def cached_sha256_file(
    path: Any,
    cache: MutableMapping[Any, str],
    *,
    hasher: Callable[[Any], str] = sha256_file,
    normalize_key: Callable[[Any], Any] | None = None,
) -> str:
    """Return the cached SHA-256 digest for ``path``, deduplicating via ``normalize_key``."""
    resolve_key = _resolve_path_key if normalize_key is None else normalize_key
    key = resolve_key(path)
    digest = cache.get(key)
    if digest is not None:
        return digest
    digest = hasher(key)
    cache[key] = digest
    return digest


def prefetch_sha256(
    paths: Iterable[Any],
    cache: MutableMapping[Any, str],
    *,
    workers: int = 1,
    hasher: Callable[[Any], str] = sha256_file,
    normalize_key: Callable[[Any], Any] | None = None,
    ignore_resolve_errors: bool = True,
) -> None:
    """Hash unique regular files into ``cache``, using a thread pool when ``workers > 1``."""
    resolve_key = _resolve_path_key if normalize_key is None else normalize_key
    unique_keys: list[Any] = []
    seen: set[Any] = set()
    for path in paths:
        if ignore_resolve_errors:
            try:
                key = resolve_key(path)
            except OSError:
                continue
        else:
            key = resolve_key(path)
        if key not in cache and key not in seen and os.path.isfile(key):
            seen.add(key)
            unique_keys.append(key)
    if not unique_keys:
        return
    max_workers = max(1, workers)
    if max_workers <= 1 or len(unique_keys) == 1:
        for key in unique_keys:
            cache[key] = hasher(key)
        return
    with ThreadPoolExecutor(max_workers=min(max_workers, len(unique_keys))) as pool:
        futures = [(key, pool.submit(hasher, key)) for key in unique_keys]
        for key, fut in futures:
            cache[key] = fut.result()


def clean_safety_env(
    extra: Mapping[str, str] | None = None,
    *,
    base_env: Mapping[str, str] | None = None,
) -> dict[str, str]:
    """Return a copy of the environment with all canonical ``RUSTAUTO_*`` safety vars scrubbed."""
    env = dict(os.environ if base_env is None else base_env)
    for key in SAFETY_ENV_VARS:
        env.pop(key, None)
    if extra:
        env.update(extra)
    return env


def detect_installed_prefix(script_dir: Path, prefix: Path | None = None) -> Path | None:
    """Return the resolved ``prefix`` if explicitly passed, or auto-detect an installed prefix.

    When a helper script runs from ``<prefix>/scripts/``, ``<prefix>/share/rustauto``
    is present while repository ``tests/validation`` is absent; in that case this
    returns ``<prefix>``. In a source checkout without ``--prefix``, returns ``None``.
    """
    if prefix is not None:
        return prefix.resolve()
    candidate = script_dir.parent
    if (candidate / "share" / "rustauto").is_dir() and not (candidate / "Makefile").is_file():
        return candidate.resolve()
    return None


def find_validation_file(
    root_dir: Path,
    filename: str,
    prefix: Path | None = None,
) -> Path:
    """Locate a validation source file under ``--prefix`` or the source repository.

    Fails closed when ``prefix`` is provided and ``share/rustauto/validation/<filename>``
    is missing.
    """
    name = Path(filename).name
    if prefix is not None:
        staged = prefix / "share" / "rustauto" / "validation" / name
        if staged.is_file():
            return staged
        raise RuntimeError(
            f"Missing staged validation source under prefix: {staged}"
        )
    repo_path = root_dir / "tests" / "validation" / name
    if repo_path.is_file():
        return repo_path
    staged_fallback = root_dir / "share" / "rustauto" / "validation" / name
    if staged_fallback.is_file():
        return staged_fallback
    raise RuntimeError(f"Missing validation source file: {repo_path}")


def find_bsp_dir(root_dir: Path, prefix: Path | None = None) -> Path:
    """Locate the ``bsp/`` asset directory under ``--prefix`` or the source repository."""
    if prefix is not None:
        staged = prefix / "share" / "rustauto" / "bsp"
        if staged.is_dir():
            return staged
        raise RuntimeError(f"Missing staged BSP directory under prefix: {staged}")
    repo_bsp = root_dir / "bsp"
    if repo_bsp.is_dir():
        return repo_bsp
    staged_fallback = root_dir / "share" / "rustauto" / "bsp"
    if staged_fallback.is_dir():
        return staged_fallback
    raise RuntimeError(f"Missing BSP directory: {repo_bsp}")


def find_qualification_dir(root_dir: Path, prefix: Path | None = None) -> Path:
    """Locate the ``qualification/`` directory under ``--prefix`` or the source repository."""
    if prefix is not None:
        staged = prefix / "share" / "rustauto" / "qualification"
        if staged.is_dir():
            return staged
        raise RuntimeError(f"Missing staged qualification directory under prefix: {staged}")
    repo_qual = root_dir / "qualification"
    if repo_qual.is_dir():
        return repo_qual
    staged_fallback = root_dir / "share" / "rustauto" / "qualification"
    if staged_fallback.is_dir():
        return staged_fallback
    raise RuntimeError(f"Missing qualification directory: {repo_qual}")


def find_start_object(
    root_dir: Path,
    target_sysroot: Path,
    build_bsp_name: str,
    prefix: Path | None = None,
) -> Path | None:
    """Locate a pre-assembled startup object for ``target_sysroot``.

    In installed-prefix mode, checks ``<sysroot>/start.o`` and
    ``<sysroot>/self-contained/start.o``. In repo mode, prefers
    ``build/bsp/<build_bsp_name>`` and falls back to the sysroot startup object.
    """
    if prefix is not None:
        candidates = [
            target_sysroot / "start.o",
            target_sysroot / "self-contained" / "start.o",
        ]
    else:
        candidates = [
            root_dir / "build" / "bsp" / build_bsp_name,
            target_sysroot / "start.o",
            target_sysroot / "self-contained" / "start.o",
        ]
    for cand in candidates:
        if cand.is_file():
            return cand
    return None
