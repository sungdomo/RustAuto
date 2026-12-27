; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=asm %s -o - | %FileCheck %s --check-prefix=ASM
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj %s -o %t.o
; RUN: %llvm-objdump -r %t.o | %FileCheck %s --check-prefix=RELOC

@near_init = global i32 123, section ".zdata", align 4
@near_zero = global i32 0, section ".zbss", align 4

; ASM-LABEL: read_near:
; ASM-NOT: movh.a
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM-DAG: ld.w {{d[0-9]+}}, near_init
; ASM-DAG: ld.w {{d[0-9]+}}, near_zero

; RELOC-DAG: R_TRICORE_18ABS near_init
; RELOC-DAG: R_TRICORE_18ABS near_zero

define i32 @read_near() {
  %v0 = load i32, ptr @near_init, align 4
  %v1 = load i32, ptr @near_zero, align 4
  %s = add i32 %v0, %v1
  ret i32 %s
}
