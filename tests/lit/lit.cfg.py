import os
import shutil

import lit.formats

config = globals()["config"]

config.name = "RustAuto"
config.test_format = lit.formats.ShTest(True)
config.suffixes = [".ll", ".s", ".c", ".cpp"]
config.test_source_root = os.path.dirname(__file__)

repo_root = os.path.abspath(os.path.join(config.test_source_root, "..", ".."))
bin_dir = os.path.join(repo_root, "build", "llvm-rustc", "bin")

def tool(name):
    p = os.path.join(bin_dir, name)
    return p if os.path.exists(p) else name

config.substitutions.append(("%repo", repo_root))
config.substitutions.append(("%clang", tool("clang")))
config.substitutions.append(("%opt", tool("opt")))
config.substitutions.append(("%llc", tool("llc")))
config.substitutions.append(("%llvm-mc", tool("llvm-mc")))
config.substitutions.append(("%llvm-objdump", tool("llvm-objdump")))
config.substitutions.append(("%lld", tool("lld")))
fc = tool("FileCheck")
if not os.path.exists(fc):
    fc = shutil.which("FileCheck") or shutil.which("FileCheck-22") or "/usr/lib/llvm-22/bin/FileCheck"
config.substitutions.append(("%FileCheck", fc))
dd = tool("llvm-dwarfdump")
if not os.path.exists(dd):
    dd = shutil.which("llvm-dwarfdump") or shutil.which("llvm-dwarfdump-22") or "/usr/lib/llvm-22/bin/llvm-dwarfdump"
config.substitutions.append(("%llvm-dwarfdump", dd))
config.substitutions.append(("%not", tool("not")))
config.substitutions.append(("%readelf", "readelf"))
