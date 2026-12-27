; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=asm %repo/tests/codegen/rh850_p0_abi.ll -o - | %FileCheck %s --check-prefix=ASM
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj %repo/tests/codegen/rh850_p0_abi.ll -o %t.g4.o
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -filetype=obj %repo/tests/codegen/rh850_p0_abi.ll -o %t.fxu.o
; RUN: %readelf -h %t.g4.o | %FileCheck %s --check-prefix=HDR-G4
; RUN: %readelf -h %t.fxu.o | %FileCheck %s --check-prefix=HDR-FXU
; RUN: %readelf -r %t.g4.o | %FileCheck %s --check-prefix=RELOC

; ASM-LABEL: test_sda:
; ASM-NOT: addi sda_counter, gp
; ASM: ld.w sda_counter[gp], r{{[0-9]+}}
; ASM: st.w r{{[0-9]+}}, sda_counter[gp]
; ASM-LABEL: test_sret:
; ASM: mov r6, r10
; ASM-LABEL: test_alloca:
; ASM: mov r3, r29
; ASM: mov r29, r3

; HDR-G4: Flags: 0x301501
; HDR-FXU: Flags: 0x301505

; RELOC: {{00000[0-9a-f]0a}}
