; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=asm %repo/tests/codegen/tricore_p0_abi.ll -o - | %FileCheck %s --check-prefix=ASM
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj %repo/tests/codegen/tricore_p0_abi.ll -o %t.o
; RUN: %readelf -h %t.o | %FileCheck %s --check-prefix=HDR
; RUN: %readelf -r %t.o | %FileCheck %s --check-prefix=RELOC

; ASM-LABEL: test_sda:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.w {{d[0-9]+}}, [a0]sda_counter
; ASM: st.w [a0]sda_counter, {{d[0-9]+}}
; ASM-LABEL: test_byval:
; ASM: lea a2, [a10]0
; ASM-LABEL: test_sret:
; ASM: mov.aa a2, a4
; ASM-LABEL: test_varargs:
; ASM: lea a2, [a10]4
; ASM: st.w [a10], d0
; ASM-LABEL: test_alloca:
; ASM: mov.aa a14, a10
; ASM-NOT: mov.aa a10, a14
; ASM: ret

; HDR: Flags: 0x80000

; RELOC: 00000405
