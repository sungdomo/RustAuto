; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefixes=CHECK,G4MH
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefixes=CHECK,FXU
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -mattr=-fpu -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefix=SOFT

declare float @llvm.fmuladd.f32(float, float, float)
declare double @llvm.fmuladd.f64(double, double, double)
declare <4 x float> @llvm.fmuladd.v4f32(<4 x float>, <4 x float>, <4 x float>)

define float @test_f32_contract_add(float %a, float %b, float %c) {
; CHECK-LABEL: test_f32_contract_add:
; CHECK: fmaf.s
; CHECK-NOT: mulf.s
; CHECK-NOT: addf.s
; SOFT-LABEL: test_f32_contract_add:
; SOFT-NOT: fmaf.s
; SOFT: jarl __mulsf3
; SOFT: jarl __addsf3
  %m = fmul contract float %a, %b
  %r = fadd contract float %m, %c
  ret float %r
}

define float @test_f32_contract_sub(float %a, float %b, float %c) {
; CHECK-LABEL: test_f32_contract_sub:
; CHECK: fmsf.s
; CHECK-NOT: mulf.s
; CHECK-NOT: subf.s
; SOFT-LABEL: test_f32_contract_sub:
; SOFT-NOT: fmsf.s
; SOFT: jarl __mulsf3
; SOFT: jarl __subsf3
  %m = fmul contract float %a, %b
  %r = fsub contract float %m, %c
  ret float %r
}

define float @test_f32_fmuladd(float %a, float %b, float %c) {
; CHECK-LABEL: test_f32_fmuladd:
; CHECK: fmaf.s
; CHECK-NOT: mulf.s
; CHECK-NOT: addf.s
; SOFT-LABEL: test_f32_fmuladd:
; SOFT-NOT: fmaf.s
; SOFT: jarl __mulsf3
; SOFT: jarl __addsf3
  %r = call float @llvm.fmuladd.f32(float %a, float %b, float %c)
  ret float %r
}

define float @test_f32_no_contract(float %a, float %b, float %c) {
; CHECK-LABEL: test_f32_no_contract:
; CHECK: mulf.s
; CHECK: addf.s
; CHECK-NOT: fmaf.s
  %m = fmul float %a, %b
  %r = fadd float %m, %c
  ret float %r
}

define double @test_f64_contract_add(double %a, double %b, double %c) {
; CHECK-LABEL: test_f64_contract_add:
; CHECK: mulf.d
; CHECK: addf.d
; CHECK-NOT: fma
  %m = fmul contract double %a, %b
  %r = fadd contract double %m, %c
  ret double %r
}

define double @test_f64_fmuladd(double %a, double %b, double %c) {
; CHECK-LABEL: test_f64_fmuladd:
; CHECK: mulf.d
; CHECK: addf.d
; CHECK-NOT: fma
  %r = call double @llvm.fmuladd.f64(double %a, double %b, double %c)
  ret double %r
}

define <4 x float> @test_v4f32_contract_add(<4 x float> %a, <4 x float> %b, <4 x float> %c) {
; G4MH-LABEL: test_v4f32_contract_add:
; G4MH-NOT: fmaf.s4
; FXU-LABEL: test_v4f32_contract_add:
; FXU: fmaf.s4
; FXU-NOT: mulf.s4
; FXU-NOT: addf.s4
  %m = fmul contract <4 x float> %a, %b
  %r = fadd contract <4 x float> %m, %c
  ret <4 x float> %r
}

define <4 x float> @test_v4f32_contract_sub(<4 x float> %a, <4 x float> %b, <4 x float> %c) {
; G4MH-LABEL: test_v4f32_contract_sub:
; G4MH-NOT: fmsf.s4
; FXU-LABEL: test_v4f32_contract_sub:
; FXU: fmsf.s4
; FXU-NOT: mulf.s4
; FXU-NOT: subf.s4
  %m = fmul contract <4 x float> %a, %b
  %r = fsub contract <4 x float> %m, %c
  ret <4 x float> %r
}

define <4 x float> @test_v4f32_fmuladd(<4 x float> %a, <4 x float> %b, <4 x float> %c) {
; G4MH-LABEL: test_v4f32_fmuladd:
; G4MH-NOT: fmaf.s4
; FXU-LABEL: test_v4f32_fmuladd:
; FXU: fmaf.s4
; FXU-NOT: mulf.s4
; FXU-NOT: addf.s4
  %r = call <4 x float> @llvm.fmuladd.v4f32(<4 x float> %a, <4 x float> %b, <4 x float> %c)
  ret <4 x float> %r
}

define <4 x float> @test_v4f32_no_contract(<4 x float> %a, <4 x float> %b, <4 x float> %c) {
; FXU-LABEL: test_v4f32_no_contract:
; FXU: mulf.s4
; FXU: addf.s4
; FXU-NOT: fmaf.s4
  %m = fmul <4 x float> %a, %b
  %r = fadd <4 x float> %m, %c
  ret <4 x float> %r
}
