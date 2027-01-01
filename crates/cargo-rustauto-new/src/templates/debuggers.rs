use super::*;
use crate::ResolvedAssets;
use rustauto_targets::catalog::CatalogTarget;

pub fn render_debug_cmm(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
) -> String {
    let default_cores = resolve_cpu_debugger_device(target.cpu_profile, cpu).default_cores;
    render_debug_cmm_with_cores(project_name, target, cpu, template, board, default_cores)
}

pub fn render_debug_cmm_with_cores(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
    cores: usize,
) -> String {
    let profile = DebuggerProfile::resolve_with_cores(target, cpu, template, board, cores);
    let default_elf =
        DebuggerProfile::artifacts_with_cores(project_name, target, template, cores).debug_elf;
    let entry_sym = profile.entry_symbol;
    let banner = profile.t32_banner;
    let trap_bp_blocks = trap_breakpoints(target)
        .iter()
        .map(|sym| format!("IF sYmbol.EXIST({sym})\n(\n  Break.Set {sym} /Program\n)"))
        .collect::<Vec<_>>()
        .join("\n");
    let sfr_hint = sfr_peripherals(target).join(", ");
    let ram_load_block = match profile.t32_mailbox_range {
        Some(mailbox_range) => format!(
            "  ; Clear RAM-HIL mailbox before loading\n  Data.Set D:{mailbox_range} %Long 0x0\n  Data.LOAD.Elf \"&elf\""
        ),
        None => "  Data.LOAD.Elf \"&elf\"".to_string(),
    };
    let lower_views_block = match profile.t32_mailbox_range {
        Some(mailbox_range) => format!(
            r#"IF sYmbol.EXIST(_SEGGER_RTT)
(
  WinPOS 0% 60% 25% 40%
  Frame.view /Locals /Caller
  WinPOS 25% 60% 25% 40%
  Data.dump D:{mailbox_range} /Long
  WinPOS 50% 60% 25% 40%
  Trace.List
  ; Attach TRACE32 SEGGER RTT console to _SEGGER_RTT (fallback: Var.View _SEGGER_RTT)
  TERM.RESet
  TERM.METHOD SEGGER _SEGGER_RTT
  TERM.MODE STRING
  WinPOS 75% 60% 25% 40%
  TERM.view
)
ELSE
(
  WinPOS 0% 60% 34% 40%
  Frame.view /Locals /Caller
  WinPOS 34% 60% 33% 40%
  Data.dump D:{mailbox_range} /Long
  WinPOS 67% 60% 33% 40%
  Trace.List
)"#
        ),
        None => r#"IF sYmbol.EXIST(_SEGGER_RTT)
(
  WinPOS 0% 60% 35% 40%
  Frame.view /Locals /Caller
  WinPOS 35% 60% 30% 40%
  Trace.List
  ; Attach TRACE32 SEGGER RTT console to _SEGGER_RTT (fallback: Var.View _SEGGER_RTT)
  TERM.RESet
  TERM.METHOD SEGGER _SEGGER_RTT
  TERM.MODE STRING
  WinPOS 65% 60% 35% 40%
  TERM.view
)
ELSE
(
  WinPOS 0% 60% 55% 40%
  Frame.view /Locals /Caller
  WinPOS 55% 60% 45% 40%
  Trace.List
)"#
        .to_string(),
    };
    let active_cores_hint = profile.active_winidea_cores().join(", ");
    let max_cores = match target.arch {
        Architecture::TriCore => 6,
        Architecture::Rh850 => 4,
    };

    format!(
        r#"; =============================================================================
; RustAuto Lauterbach TRACE32 Script — {banner} ({project_name})
; =============================================================================
; Usage:
;   DO debug.cmm [path/to/firmware.elf] [{t32_cpu}] [ram|flash] [cores]
;
; Target: {triple} (board: {board}, cores: {core_count} [{active_cores_hint}])
; Starter SFR peripherals: {sfr_hint}
; =============================================================================

ENTRY &elf &cpu &mode &cores
LOCAL &mode_lc &confirm &core_idx &core_list

IF "&elf"==""
(
  &elf="{default_elf}"
)
IF "&cpu"==""
(
  &cpu="{t32_cpu}"
)
IF "&mode"==""
(
  &mode="{t32_mode}"
)
IF "&cores"==""
(
  &cores="{core_count}"
)

&mode_lc=STRing.LoWeR("&mode")
IF "&mode_lc"!="ram"&&"&mode_lc"!="flash"
(
  PRINT %ERROR "Invalid mode '&mode' (expected 'ram' or 'flash')"
  ENDDO FALSE()
)
IF &cores<1||&cores>{max_cores}
(
  PRINT %ERROR "Invalid core count '&cores' (expected integer in 1..={max_cores})"
  ENDDO FALSE()
)

RESet
SYStem.CPU &cpu
IF &cores>1
(
  &core_list="1."
  &core_idx=2
  WHILE &core_idx<=&cores
  (
    &core_list="&core_list "+FORMAT.DECIMAL(0.,&core_idx)+"."
    &core_idx=&core_idx+1
  )
  CORE.ASSIGN &core_list
)
SYStem.Up

IF "&mode_lc"=="flash"
(
  DIALOG.YESNO "{flash_guard_prompt}"
  ENTRY &confirm
  IF !&confirm
  (
    PRINT %ERROR "{flash_abort_msg}"
    ENDDO FALSE()
  )

  FLASH.ReProgram ALL /Erase
  Data.LOAD.Elf "&elf"
  FLASH.ReProgram off
  SYStem.RESetTarget
)
ELSE IF "&mode_lc"=="ram"
(
{ram_load_block}
)
ELSE
(
  PRINT %ERROR "Invalid mode '&mode' (expected 'ram' or 'flash')"
  ENDDO FALSE()
)

IF sYmbol.EXIST({entry_sym})
(
  Break.Set {entry_sym} /Program
)
IF sYmbol.EXIST(_halt)
(
  Break.Set _halt /Program
)
{trap_bp_blocks}

; Starter source, register, SFR peripheral, call stack, trace, and RTT console views
WinCLEAR
WinPOS 0% 0% 55% 60%
List.auto
WinPOS 55% 0% 45% 35%
Register.view /SpotLight
WinPOS 55% 35% 45% 25%
PER.view
{lower_views_block}

ENDDO
"#,
        t32_cpu = profile.device_name,
        t32_mode = profile.t32_default_mode,
        flash_guard_prompt = profile.t32_flash_guard_prompt,
        flash_abort_msg = profile.t32_flash_abort_msg,
        triple = target.triple,
        board = board.as_str(),
        core_count = profile.cores,
    )
}

pub fn render_gdbinit(
    project_name: &str,
    target: &CatalogTarget,
    template: TemplateKind,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    let profile = DebuggerProfile::resolve(target, target.default_cpu, template, board);
    let entry_sym = profile.entry_symbol;
    let arch_title = match target.cpu_profile {
        CpuProfile::Tc162 => "TriCore TC1.6.2",
        CpuProfile::Tc18 => "TriCore TC1.8",
        CpuProfile::G3m | CpuProfile::G4mh => "RH850",
    };
    let (reg_cmd, reg_doc, tc18_init) = match target.arch {
        Architecture::TriCore => (
            "info registers d2 d14 d15 a0 a1 a8 a9 a10 a11 pc psw pcxi fcx lcx",
            "Inspect TriCore return register (d2), trap class/TIN (d14/d15), SDA bases (a0/a1/a8/a9), stack (a10), return addr (a11), and CSA state.",
            if target.cpu_profile == CpuProfile::Tc18 {
                "set $rustauto_tc18 = 1\n"
            } else {
                "set $rustauto_tc18 = 0\n"
            },
        ),
        Architecture::Rh850 => (
            "info registers r3 r4 r5 r10 r30 r31 pc psw eiic feic eipc fepc",
            "Inspect RH850 stack (r3/sp), gp (r4), tp (r5), return/vector ID (r10), ep (r30), lp (r31), pc, psw, and exception cause/PC registers (eiic, feic, eipc, fepc).",
            "",
        ),
    };
    let trap_bps = trap_breakpoints(target)
        .iter()
        .map(|sym| format!("    break {sym}"))
        .collect::<Vec<_>>()
        .join("\n");
    let gdb_helper = escape_quoted(&resolved_gdb_helper_path(assets));

    format!(
        r#"# RustAuto GDB Init — {project_name} ({triple}, board: {board})
set pagination off
set confirm off
set print pretty on
set disassemble-next-line auto
{tc18_init}
define rustauto-regs
  printf "=== {arch_title} Key Registers ===\n"
  {reg_cmd}
end
document rustauto-regs
{reg_doc}
end

define rustauto-connect
  if $argc > 1
    printf "Usage: rustauto-connect [host:port]\n"
  else
    if $argc == 1
      target remote $arg0
    else
      target remote localhost:{port}
    end
    break {entry_sym}
    break _halt
{trap_bps}
  end
end
document rustauto-connect
Connect (or reconnect) to the remote GDB server (default: localhost:{port}) and set entry/trap breakpoints.
Usage: rustauto-connect [host:port]
end

# Load RustAuto Python GDB decoders (rustauto-csa, rustauto-trap, rustauto-exc, rustauto-watch)
# and auto-register Rust (lib/rustlib/etc/gdb_lookup.py) + C++17 (rustauto-cxx) pretty-printers.
# To allow GDB to auto-load local scripts or toolchain printers when launching gdb-multiarch
# directly (or use the bundled `rust-gdb` wrapper), add to ~/.gdbinit:
#   add-auto-load-safe-path /path/to/rustauto/lib/rustlib/etc
# If gdb-multiarch is built without Python support, GDB prints a warning below while
# rustauto-regs and rustauto-connect above remain active.
python
import gdb
import os
import shutil


def _rustauto_find_helper():
    _candidates = ["{gdb_helper}"]
    _seen = set()

    def _add_walk(start_dir):
        if not start_dir:
            return
        cur = os.path.abspath(start_dir)
        while cur and cur not in _seen:
            _seen.add(cur)
            _candidates.append(os.path.join(cur, "bsp", "common", "rustauto_gdb.py"))
            _candidates.append(
                os.path.join(cur, "share", "rustauto", "bsp", "common", "rustauto_gdb.py")
            )
            parent = os.path.dirname(cur)
            if parent == cur:
                break
            cur = parent

    # 1. Explicit toolchain environment prefixes (after resolved scaffold helper).
    for _env_key in ("RUSTAUTO_PREFIX", "RUSTAUTO_TOOLCHAIN_DIR"):
        _prefix = os.environ.get(_env_key, "").strip()
        if _prefix:
            _candidates.append(
                os.path.join(_prefix, "share", "rustauto", "bsp", "common", "rustauto_gdb.py")
            )
            _candidates.append(os.path.join(_prefix, "bsp", "common", "rustauto_gdb.py"))

    # 2. Sourced .gdbinit directory upward walk.
    try:
        if os.path.isdir("/proc/self/fd"):
            for _fd in os.listdir("/proc/self/fd"):
                try:
                    _target = os.readlink(os.path.join("/proc/self/fd", _fd))
                except OSError:
                    continue
                if _target.endswith(".gdbinit"):
                    _add_walk(os.path.dirname(os.path.abspath(_target)))
                    _add_walk(os.path.dirname(os.path.realpath(_target)))
    except Exception:
        pass

    try:
        if os.path.isfile("/proc/self/cmdline"):
            with open("/proc/self/cmdline", "rb") as _cmd_fh:
                _argv = [
                    a.decode("utf-8", "surrogateescape")
                    for a in _cmd_fh.read().split(b"\0")
                    if a
                ]
            for _i, _arg in enumerate(_argv):
                _script = None
                if _arg in ("-x", "--command") and _i + 1 < len(_argv):
                    _script = _argv[_i + 1]
                elif _arg.startswith("-x="):
                    _script = _arg[3:]
                elif _arg.startswith("--command="):
                    _script = _arg[10:]
                elif _arg.endswith(".gdbinit"):
                    _script = _arg
                if _script:
                    _add_walk(os.path.dirname(os.path.abspath(_script)))
                    _add_walk(os.path.dirname(os.path.realpath(_script)))
    except Exception:
        pass

    # 3. Toolchain prefixes discovered via rust-gdb / rustc on PATH.
    for _tool in ("rust-gdb", "rustc"):
        _bin = shutil.which(_tool)
        if _bin:
            for _resolved in (_bin, os.path.realpath(_bin)):
                _prefix = os.path.dirname(os.path.dirname(os.path.abspath(_resolved)))
                _candidates.append(
                    os.path.join(_prefix, "share", "rustauto", "bsp", "common", "rustauto_gdb.py")
                )
                _candidates.append(os.path.join(_prefix, "bsp", "common", "rustauto_gdb.py"))

    # 4. Fallback: walk upward from loaded ELF directory and CWD.
    try:
        _prog = gdb.current_progspace()
        _prog_file = _prog.filename if _prog is not None else None
        if _prog_file:
            _add_walk(os.path.dirname(os.path.abspath(_prog_file)))
            _add_walk(os.path.dirname(os.path.realpath(_prog_file)))
    except Exception:
        pass

    _add_walk(os.getcwd())

    for _path in _candidates:
        if _path and os.path.isfile(_path):
            return _path
    return None


_helper_path = _rustauto_find_helper()
if _helper_path:
    with open(_helper_path, "rb") as _fh:
        exec(compile(_fh.read(), _helper_path, "exec"), globals())
else:
    print("WARNING: RustAuto GDB Python helper not found at {gdb_helper} (rustauto-regs remains available)")
end

# Attempt initial remote connection last so connection failures never abort helper registration.
python
import gdb

_prev_timeout = None
_had_timeout = False
try:
    _prev_timeout = gdb.parameter("tcp connect-timeout")
    _had_timeout = True
    gdb.execute("set tcp connect-timeout 1")
except gdb.error:
    pass

try:
    gdb.execute("rustauto-connect")
except gdb.error as _err:
    gdb.write(
        "WARNING: Could not connect to remote GDB server on localhost:{port} ("
        + str(_err)
        + ").\n"
        + "         All RustAuto commands and pretty-printers remain loaded.\n"
        + "         Start the GDB server and run 'rustauto-connect' (or 'rustauto-connect host:port').\n"
    )
finally:
    if _had_timeout:
        try:
            _restore = "unlimited" if _prev_timeout is None else str(_prev_timeout)
            gdb.execute("set tcp connect-timeout " + _restore)
        except gdb.error:
            pass
end
"#,
        triple = target.triple,
        board = board.as_str(),
        port = profile.gdb_port,
    )
}

pub fn render_pls_ude_wsx(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    let default_cores = resolve_cpu_debugger_device(target.cpu_profile, cpu).default_cores;
    render_pls_ude_wsx_with_cores(
        project_name,
        target,
        cpu,
        template,
        board,
        assets,
        default_cores,
    )
}

pub fn render_pls_ude_wsx_with_cores(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
    assets: &ResolvedAssets,
    cores: usize,
) -> String {
    let profile = DebuggerProfile::resolve_with_cores(target, cpu, template, board, cores);
    let default_elf =
        DebuggerProfile::artifacts_with_cores(project_name, target, template, cores).debug_elf;
    let entry_sym = profile.entry_symbol;
    let arch_name = profile.arch_label;
    let device_name = profile.device_name;
    let cores_xml = profile
        .active_ude_cores()
        .iter()
        .map(|core| format!("    <Core>{core}</Core>"))
        .collect::<Vec<_>>()
        .join("\n");
    let interface_hint = profile.ude_interface;
    let trap_bps_xml = trap_breakpoints(target)
        .iter()
        .map(|sym| format!("    <Breakpoint Symbol=\"{sym}\" Enabled=\"true\" />"))
        .collect::<Vec<_>>()
        .join("\n");
    let sfr_views_xml = sfr_peripherals(target)
        .iter()
        .map(|periph| format!("    <SFRView Peripheral=\"{periph}\" OpenOnStart=\"true\" />"))
        .collect::<Vec<_>>()
        .join("\n");
    let svd_xml = escape_xml(&resolved_svd_path(target, assets));
    let trace_iface = trace_interface(target);

    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!--
  RustAuto PLS UDE Starter Workspace — {project_comment}
  Target: {triple_comment} (cpu: {cpu_comment}, board: {board_str})
  Open in PLS UDE, select your hardware target interface ({interface_hint}),
  and load the compiled ELF image to debug with full DWARF symbols.
-->
<UDEWorkspace version="1.0">
  <Project Name="{project_xml}" TargetTriple="{triple_xml}" BoardMode="{board_str}" />
  <Target>
    <Architecture>{arch_name}</Architecture>
    <Device>{device_name}</Device>
    <CpuProfile>{cpu_xml}</CpuProfile>
{cores_xml}
    <Interface>{interface_hint}</Interface>
  </Target>
  <Program>
    <BinaryPath>{elf_xml}</BinaryPath>
    <LoadSymbols>true</LoadSymbols>
    <ResetOnConnect>true</ResetOnConnect>
  </Program>
  <Breakpoints>
    <Breakpoint Symbol="{entry_sym}" Enabled="true" />
    <Breakpoint Symbol="_halt" Enabled="true" />
{trap_bps_xml}
  </Breakpoints>
  <Peripherals>
    <SVDFile>{svd_xml}</SVDFile>
{sfr_views_xml}
  </Peripherals>
  <Trace>
    <Enabled>true</Enabled>
    <Interface>{trace_iface}</Interface>
    <OpenTraceWindow>true</OpenTraceWindow>
  </Trace>
</UDEWorkspace>
"#,
        project_comment = sanitize_xml_comment(project_name),
        triple_comment = sanitize_xml_comment(target.triple),
        cpu_comment = sanitize_xml_comment(cpu),
        board_str = board.as_str(),
        project_xml = escape_xml(project_name),
        triple_xml = escape_xml(target.triple),
        cpu_xml = escape_xml(cpu),
        elf_xml = escape_xml(&default_elf),
    )
}

pub fn render_winidea_xjrf(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    let default_cores = resolve_cpu_debugger_device(target.cpu_profile, cpu).default_cores;
    render_winidea_xjrf_with_cores(
        project_name,
        target,
        cpu,
        template,
        board,
        assets,
        default_cores,
    )
}

pub fn render_winidea_xjrf_with_cores(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
    assets: &ResolvedAssets,
    cores: usize,
) -> String {
    let profile = DebuggerProfile::resolve_with_cores(target, cpu, template, board, cores);
    let default_elf =
        DebuggerProfile::artifacts_with_cores(project_name, target, template, cores).debug_elf;
    let entry_sym = profile.entry_symbol;
    let arch_name = profile.arch_label;
    let device_name = profile.device_name;
    let cores_xml = profile
        .active_winidea_cores()
        .iter()
        .map(|core| format!("      <Core>{core}</Core>"))
        .collect::<Vec<_>>()
        .join("\n");
    let trap_bps_xml = trap_breakpoints(target)
        .iter()
        .map(|sym| format!("        <Breakpoint Symbol=\"{sym}\" Enabled=\"true\" />"))
        .collect::<Vec<_>>()
        .join("\n");
    let sfr_views_xml = sfr_peripherals(target)
        .iter()
        .map(|periph| format!("        <SFRView Peripheral=\"{periph}\" OpenOnStart=\"true\" />"))
        .collect::<Vec<_>>()
        .join("\n");
    let svd_xml = escape_xml(&resolved_svd_path(target, assets));
    let trace_iface = trace_interface(target);

    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!--
  RustAuto TASKING winIDEA Starter Workspace — {project_comment}
  Target: {triple_comment} (cpu: {cpu_comment}, board: {board_str})
  Open in TASKING winIDEA (iC7mini / BlueBox) to download and debug the ELF image.
-->
<Root>
  <Options>
    <Project Name="{project_xml}" TargetTriple="{triple_xml}" BoardMode="{board_str}" />
    <Hardware>
      <Emulator>iC7mini</Emulator>
      <Architecture>{arch_name}</Architecture>
      <Device>{device_name}</Device>
      <SubCPU>{device_name}</SubCPU>
{cores_xml}
      <CpuProfile>{cpu_xml}</CpuProfile>
    </Hardware>
    <Debug>
      <DownloadFiles>
        <File Path="{elf_xml}" Format="ELF" LoadCode="true" LoadSymbols="true" />
      </DownloadFiles>
      <Breakpoints>
        <Breakpoint Symbol="{entry_sym}" Enabled="true" />
        <Breakpoint Symbol="_halt" Enabled="true" />
{trap_bps_xml}
      </Breakpoints>
      <SFRViews>
        <SVDFile>{svd_xml}</SVDFile>
{sfr_views_xml}
      </SFRViews>
      <Trace>
        <Enabled>true</Enabled>
        <Interface>{trace_iface}</Interface>
        <OpenAnalyzerWindow>true</OpenAnalyzerWindow>
      </Trace>
    </Debug>
  </Options>
</Root>
"#,
        project_comment = sanitize_xml_comment(project_name),
        triple_comment = sanitize_xml_comment(target.triple),
        cpu_comment = sanitize_xml_comment(cpu),
        board_str = board.as_str(),
        project_xml = escape_xml(project_name),
        triple_xml = escape_xml(target.triple),
        cpu_xml = escape_xml(cpu),
        elf_xml = escape_xml(&default_elf),
    )
}

pub fn render_csplus_mtpj(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
) -> String {
    let default_cores = resolve_cpu_debugger_device(target.cpu_profile, cpu).default_cores;
    render_csplus_mtpj_with_cores(project_name, target, cpu, template, board, default_cores)
}

pub fn render_csplus_mtpj_with_cores(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
    cores: usize,
) -> String {
    let profile = DebuggerProfile::resolve_with_cores(target, cpu, template, board, cores);
    let artifacts = DebuggerProfile::artifacts_with_cores(project_name, target, template, cores);
    let default_elf = artifacts.debug_elf;
    let entry_sym = profile.entry_symbol;
    let device_id = profile.device_name;
    let cores_xml = profile
        .active_winidea_cores()
        .iter()
        .map(|core| format!("    <CpuCore>{core}</CpuCore>"))
        .collect::<Vec<_>>()
        .join("\n");
    let debug_tool = if board == BoardMode::Iss {
        "RH850 Simulator (ISS)"
    } else {
        "RH850 E2 Emulator"
    };

    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!--
  RustAuto Renesas CS+ Starter Project — {project_comment}
  Target: {triple_comment} (cpu: {cpu_comment}, device: {device_id}, board: {board_str})
  Open in Renesas CS+ for CC (with RH850 ISS or E2 Emulator) and run debug_csplus.py
  or download {elf_comment} to debug with full DWARF symbols.
-->
<MicomToolCommonProjectFile Version="1.00">
  <CreatorType Name="CubeSuite+" Version="V8.11.00" />
  <Project Name="{project_xml}" TargetTriple="{triple_xml}" BoardMode="{board_str}">
    <Device>{device_id}</Device>
{cores_xml}
    <CpuProfile>{cpu_xml}</CpuProfile>
    <DebugTool>{debug_tool}</DebugTool>
    <DownloadFiles>
      <File Path="{elf_xml}" Format="ELF" LoadCode="true" LoadSymbols="true" />
    </DownloadFiles>
    <Breakpoints>
      <Breakpoint Symbol="{entry_sym}" Enabled="true" />
      <Breakpoint Symbol="_halt" Enabled="true" />
    </Breakpoints>
  </Project>
</MicomToolCommonProjectFile>
"#,
        project_comment = sanitize_xml_comment(project_name),
        triple_comment = sanitize_xml_comment(target.triple),
        cpu_comment = sanitize_xml_comment(cpu),
        elf_comment = sanitize_xml_comment(&default_elf),
        board_str = board.as_str(),
        project_xml = escape_xml(project_name),
        triple_xml = escape_xml(target.triple),
        cpu_xml = escape_xml(cpu),
        elf_xml = escape_xml(&default_elf),
    )
}

pub fn render_csplus_debug_py(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
) -> String {
    let profile = DebuggerProfile::resolve(target, cpu, template, board);
    let artifacts = DebuggerProfile::artifacts(project_name, target, template);
    let default_elf = artifacts.debug_elf;
    let entry_sym = profile.entry_symbol;
    let device_id = profile.device_name;
    let tool_mode = if board == BoardMode::Iss {
        "Simulator"
    } else {
        "E2"
    };

    format!(
        r#"# RustAuto Renesas CS+ Python Debug Script — {project_comment}
# Target: {triple_comment} (cpu: {cpu_comment}, device: {device_id}, board: {board_str})
# Run inside CS+ Python Console (or CubeSuite+.exe /ps debug_csplus.py).

ELF_PATH = "{elf_escaped}"
DEVICE_ID = "{device_id}"
DEBUG_TOOL = "{tool_mode}"
ENTRY_SYMBOL = "{entry_sym}"
HALT_SYMBOL = "_halt"


def run_session():
    debugger.Connect()
    debugger.Download.LoadModule(ELF_PATH, DownloadOption.All)
    debugger.Breakpoint.Set(ENTRY_SYMBOL)
    debugger.Breakpoint.Set(HALT_SYMBOL)
    debugger.Reset()
    debugger.Go()
    for reg in ("r3", "r4", "r5", "r10", "r30", "r31", "pc", "psw"):
        print("{{}} = 0x{{:08X}}".format(reg, debugger.Register.GetValue(reg)))


if __name__ == "__main__":
    run_session()
"#,
        project_comment = sanitize_comment(project_name),
        triple_comment = sanitize_comment(target.triple),
        cpu_comment = sanitize_comment(cpu),
        board_str = board.as_str(),
        elf_escaped = escape_quoted(&default_elf),
    )
}

pub fn render_e2studio_launch(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    board: BoardMode,
) -> String {
    let profile = DebuggerProfile::resolve(target, cpu, template, board);
    let artifacts = DebuggerProfile::artifacts(project_name, target, template);
    let default_elf = artifacts.debug_elf;
    let entry_sym = profile.entry_symbol;
    let device_id = profile.device_name;
    let gdb_server_target = if board == BoardMode::Iss {
        "SIMULATOR"
    } else {
        "E2"
    };

    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!--
  RustAuto Renesas e2 studio Launch Configuration — {project_comment}
  Target: {triple_comment} (cpu: {cpu_comment}, device: {device_id}, board: {board_str})
  Import into Renesas e2 studio (Run -> Debug Configurations -> Renesas GDB Hardware Debugging).
-->
<launchConfiguration type="com.renesas.cdt.launch.dsf.gdbremote.launchConfigurationType">
    <stringAttribute key="com.renesas.cdt.core.targetDevice" value="{device_id}"/>
    <stringAttribute key="com.renesas.cdt.core.targetFamily" value="RH850"/>
    <stringAttribute key="com.renesas.cdt.core.cpuProfile" value="{cpu_xml}"/>
    <stringAttribute key="com.renesas.cdt.core.debugTarget" value="{gdb_server_target}"/>
    <stringAttribute key="org.eclipse.cdt.launch.PROGRAM_NAME" value="{elf_xml}"/>
    <stringAttribute key="org.eclipse.cdt.launch.PROJECT_ATTR" value="{project_xml}"/>
    <booleanAttribute key="org.eclipse.cdt.debug.gdbjtag.core.setStopAt" value="true"/>
    <stringAttribute key="org.eclipse.cdt.debug.gdbjtag.core.stopAt" value="{entry_sym}"/>
    <stringAttribute key="org.eclipse.cdt.debug.gdbjtag.core.initCommands" value="break {entry_sym}&#10;break _halt"/>
    <stringAttribute key="org.eclipse.cdt.debug.gdbjtag.core.ipAddress" value="localhost"/>
    <intAttribute key="org.eclipse.cdt.debug.gdbjtag.core.portNumber" value="61234"/>
</launchConfiguration>
"#,
        project_comment = sanitize_xml_comment(project_name),
        triple_comment = sanitize_xml_comment(target.triple),
        cpu_comment = sanitize_xml_comment(cpu),
        board_str = board.as_str(),
        cpu_xml = escape_xml(cpu),
        elf_xml = escape_xml(&default_elf),
        project_xml = escape_xml(project_name),
    )
}
