; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -function-sections -filetype=obj %s -o %t.o
; RUN: %lld -flavor gnu --gc-sections -z dead-reloc-in-nonalloc=.debug_info=0xffffffff -e _start %t.o -o %t.elf
; RUN: %llvm-dwarfdump --verify %t.elf
; RUN: %llvm-dwarfdump --debug-frame %t.elf | %FileCheck %s --check-prefix=FRAME
; RUN: %llvm-dwarfdump --debug-info --verbose %t.elf | %FileCheck %s --check-prefix=TOMBSTONE

define dso_local void @sink(ptr %p) #0 !dbg !7 {
entry:
  ret void, !dbg !10
}

define dso_local i32 @small_frame(i32 %x) #0 !dbg !11 {
entry:
  %buf = alloca [16 x i32], align 4
  store volatile i32 %x, ptr %buf, align 4, !dbg !12
  call void @sink(ptr %buf), !dbg !12
  %r = load volatile i32, ptr %buf, align 4, !dbg !12
  ret i32 %r, !dbg !12
}

define dso_local i32 @large_frame(i32 %x) #0 !dbg !13 {
entry:
  %buf = alloca [128 x i32], align 4
  store volatile i32 %x, ptr %buf, align 4, !dbg !14
  call void @sink(ptr %buf), !dbg !14
  %r = load volatile i32, ptr %buf, align 4, !dbg !14
  ret i32 %r, !dbg !14
}

define dso_local i32 @dyn_alloca(i32 %n) #0 !dbg !15 {
entry:
  %buf = alloca i32, i32 %n, align 4
  store volatile i32 %n, ptr %buf, align 4, !dbg !16
  call void @sink(ptr %buf), !dbg !16
  %r = load volatile i32, ptr %buf, align 4, !dbg !16
  ret i32 %r, !dbg !16
}

; Unreferenced function discarded by --gc-sections; must receive 0xffffffff tombstone.
define dso_local i32 @dead_fn(i32 %x) #0 !dbg !17 {
entry:
  %y = add i32 %x, 1, !dbg !18
  ret i32 %y, !dbg !18
}

define dso_local i32 @_start(i32 %x) #0 !dbg !19 {
entry:
  %a = call i32 @small_frame(i32 %x), !dbg !20
  %b = call i32 @large_frame(i32 %a), !dbg !20
  %c = call i32 @dyn_alloca(i32 %b), !dbg !20
  ret i32 %c, !dbg !20
}

attributes #0 = { noinline nounwind }

; FRAME: .debug_frame contents:
; FRAME: CIE
; FRAME: DW_CFA_def_cfa: {{A10|reg26}} +0
; FRAME: DW_CFA_def_cfa_offset: +64
; FRAME: CFA={{A10|reg26}}+64
; FRAME: DW_CFA_def_cfa_offset: +512
; FRAME: CFA={{A10|reg26}}+512
; FRAME: DW_CFA_def_cfa_register: {{A14|reg30}}
; FRAME: CFA={{A14|reg30}}

; TOMBSTONE: DW_TAG_subprogram
; TOMBSTONE: DW_AT_low_pc [DW_FORM_addr] (0xffffffff (dead code))
; TOMBSTONE: DW_AT_name [DW_FORM_strp] ({{.*}} = "dead_fn")

!llvm.dbg.cu = !{!0}
!llvm.module.flags = !{!3, !4, !5}

!0 = distinct !DICompileUnit(language: DW_LANG_C11, file: !1, producer: "RustAuto lit", isOptimized: true, runtimeVersion: 0, emissionKind: FullDebug, enums: !2)
!1 = !DIFile(filename: "tricore_cfi.c", directory: "/src")
!2 = !{}
!3 = !{i32 7, !"Dwarf Version", i32 4}
!4 = !{i32 2, !"Debug Info Version", i32 3}
!5 = !{i32 1, !"wchar_size", i32 4}
!6 = !DISubroutineType(types: !2)
!7 = distinct !DISubprogram(name: "sink", scope: !1, file: !1, line: 1, type: !6, scopeLine: 1, spFlags: DISPFlagDefinition, unit: !0, retainedNodes: !2)
!10 = !DILocation(line: 1, column: 1, scope: !7)
!11 = distinct !DISubprogram(name: "small_frame", scope: !1, file: !1, line: 5, type: !6, scopeLine: 5, spFlags: DISPFlagDefinition, unit: !0, retainedNodes: !2)
!12 = !DILocation(line: 6, column: 1, scope: !11)
!13 = distinct !DISubprogram(name: "large_frame", scope: !1, file: !1, line: 10, type: !6, scopeLine: 10, spFlags: DISPFlagDefinition, unit: !0, retainedNodes: !2)
!14 = !DILocation(line: 11, column: 1, scope: !13)
!15 = distinct !DISubprogram(name: "dyn_alloca", scope: !1, file: !1, line: 15, type: !6, scopeLine: 15, spFlags: DISPFlagDefinition, unit: !0, retainedNodes: !2)
!16 = !DILocation(line: 16, column: 1, scope: !15)
!17 = distinct !DISubprogram(name: "dead_fn", scope: !1, file: !1, line: 20, type: !6, scopeLine: 20, spFlags: DISPFlagDefinition, unit: !0, retainedNodes: !2)
!18 = !DILocation(line: 21, column: 1, scope: !17)
!19 = distinct !DISubprogram(name: "_start", scope: !1, file: !1, line: 25, type: !6, scopeLine: 25, spFlags: DISPFlagDefinition, unit: !0, retainedNodes: !2)
!20 = !DILocation(line: 26, column: 1, scope: !19)
