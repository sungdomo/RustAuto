; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=asm %s -o - | %FileCheck %s --check-prefix=ASM
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj %s -o %t.o
; RUN: %llvm-objdump -r %t.o | %FileCheck %s --check-prefix=RELOC

@g4 = global i32 10, align 4
@g8 = global i64 20, align 8
@gbss = global i32 0, align 4
@gro = constant i32 30, align 4
@g16 = global [4 x i32] [i32 1, i32 2, i32 3, i32 4], align 4

; ASM-LABEL: load_globals:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM-DAG: ld.w {{d[0-9]+}}, [a0]g4
; ASM-DAG: ld.w {{d[0-9]+}}, [a0]g8
; ASM-DAG: ld.w {{d[0-9]+}}, [a0]gbss
; ASM-DAG: ld.w {{d[0-9]+}}, [a1]gro
; ASM-DAG: movh.a [[A:a[0-9]+]], hi:g16
; ASM-DAG: ld.w {{d[0-9]+}}, {{\[}}[[A]]{{\]}}lo:g16

; RELOC-DAG: R_TRICORE_16SM g4
; RELOC-DAG: R_TRICORE_16SM g8
; RELOC-DAG: R_TRICORE_16SM gbss
; RELOC-DAG: R_TRICORE_16SB gro
; RELOC-DAG: R_TRICORE_HI g16
; RELOC-DAG: R_TRICORE_LO2 g16

define i32 @load_globals() {
  %a = load i32, ptr @g4, align 4
  %b64 = load i64, ptr @g8, align 8
  %b = trunc i64 %b64 to i32
  %c = load i32, ptr @gbss, align 4
  %d = load i32, ptr @gro, align 4
  %e = load i32, ptr @g16, align 4
  %s0 = add i32 %a, %b
  %s1 = add i32 %c, %d
  %s2 = add i32 %s0, %s1
  %s3 = add i32 %s2, %e
  ret i32 %s3
}

!llvm.module.flags = !{!0}
!0 = !{i32 4, !"SmallDataLimit", i32 8}
