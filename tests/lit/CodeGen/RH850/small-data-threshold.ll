; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=asm %s -o - | %FileCheck %s --check-prefix=ASM
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj %s -o %t.o
; RUN: %llvm-objdump -r %t.o | %FileCheck %s --check-prefix=RELOC

@g4 = global i32 10, align 4
@g8 = global i64 20, align 8
@gbss = global i32 0, align 4
@g16 = global [4 x i32] [i32 1, i32 2, i32 3, i32 4], align 4

; ASM-LABEL: load_globals:
; ASM-NOT: addi {{g4|g8|gbss}}, gp
; ASM-DAG: ld.w g4[gp], r{{[0-9]+}}
; ASM-DAG: ld.w g8[gp], r{{[0-9]+}}
; ASM-DAG: ld.w gbss[gp], r{{[0-9]+}}
; ASM-DAG: mov g16, r{{[0-9]+}}

; RELOC-DAG: R_V850_SDA_15_16_OFFSET g4
; RELOC-DAG: R_V850_SDA_15_16_OFFSET g8
; RELOC-DAG: R_V850_SDA_15_16_OFFSET gbss
; RELOC-DAG: R_V850_32 g16

define i32 @load_globals() {
  %a = load i32, ptr @g4, align 4
  %b64 = load i64, ptr @g8, align 8
  %b = trunc i64 %b64 to i32
  %c = load i32, ptr @gbss, align 4
  %e = load i32, ptr @g16, align 4
  %s0 = add i32 %a, %b
  %s1 = add i32 %c, %e
  %s2 = add i32 %s0, %s1
  ret i32 %s2
}

!llvm.module.flags = !{!0}
!0 = !{i32 4, !"SmallDataLimit", i32 8}
