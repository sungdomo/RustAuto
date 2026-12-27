; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=asm %s -o - | %FileCheck %s --check-prefix=ASM
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj %s -o %t.o
; RUN: %llvm-objdump -r %t.o | %FileCheck %s --check-prefix=RELOC

@g_a0 = global i32 1, section ".sdata", align 4
@g_a1 = constant i32 2, section ".sdata2", align 4
@g_a8 = global i32 3, section ".sdata3", align 4
@g_a9 = global i32 4, section ".sdata4", align 4

; ASM-LABEL: load_all_sda:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM-DAG: ld.w {{d[0-9]+}}, [a0]g_a0
; ASM-DAG: ld.w {{d[0-9]+}}, [a1]g_a1
; ASM-DAG: ld.w {{d[0-9]+}}, [a8]g_a8
; ASM-DAG: ld.w {{d[0-9]+}}, [a9]g_a9

; RELOC-DAG: R_TRICORE_16SM g_a0
; RELOC-DAG: R_TRICORE_16SB g_a1
; RELOC-DAG: R_TRICORE_16S2 g_a8
; RELOC-DAG: R_TRICORE_16S3 g_a9

define i32 @load_all_sda() {
  %v0 = load i32, ptr @g_a0, align 4
  %v1 = load i32, ptr @g_a1, align 4
  %v8 = load i32, ptr @g_a8, align 4
  %v9 = load i32, ptr @g_a9, align 4
  %s0 = add i32 %v0, %v1
  %s1 = add i32 %v8, %v9
  %s = add i32 %s0, %s1
  ret i32 %s
}
