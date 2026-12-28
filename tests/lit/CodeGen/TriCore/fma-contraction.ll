; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefixes=CHECK,TC37
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefixes=CHECK,TC49
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -mattr=-fpu -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefix=SOFT

declare float @llvm.fmuladd.f32(float, float, float)
declare double @llvm.fmuladd.f64(double, double, double)

define float @test_f32_contract_add(float %a, float %b, float %c) {
; CHECK-LABEL: test_f32_contract_add:
; CHECK: madd.f d2, d6, d4, d5
; CHECK-NOT: mul.f
; CHECK-NOT: add.f
; SOFT-LABEL: test_f32_contract_add:
; SOFT-NOT: madd.f
; SOFT: call __mulsf3
; SOFT: call __addsf3
  %m = fmul contract float %a, %b
  %r = fadd contract float %m, %c
  ret float %r
}

define float @test_f32_contract_sub(float %a, float %b, float %c) {
; CHECK-LABEL: test_f32_contract_sub:
; CHECK: msub.f d2, d6, d4, d5
; CHECK-NOT: mul.f
; CHECK-NOT: sub.f
; SOFT-LABEL: test_f32_contract_sub:
; SOFT-NOT: msub.f
; SOFT: call __mulsf3
; SOFT: call __subsf3
  %m = fmul contract float %a, %b
  %r = fsub contract float %c, %m
  ret float %r
}

define float @test_f32_fmuladd(float %a, float %b, float %c) {
; CHECK-LABEL: test_f32_fmuladd:
; CHECK: madd.f d2, d6, d4, d5
; CHECK-NOT: mul.f
; CHECK-NOT: add.f
; SOFT-LABEL: test_f32_fmuladd:
; SOFT-NOT: madd.f
; SOFT: call __mulsf3
; SOFT: call __addsf3
  %r = call float @llvm.fmuladd.f32(float %a, float %b, float %c)
  ret float %r
}

define float @test_f32_no_contract(float %a, float %b, float %c) {
; CHECK-LABEL: test_f32_no_contract:
; CHECK: mul.f
; CHECK: add.f
; CHECK-NOT: madd.f
  %m = fmul float %a, %b
  %r = fadd float %m, %c
  ret float %r
}

define double @test_f64_contract_add(double %a, double %b, double %c) {
; TC37-LABEL: test_f64_contract_add:
; TC37-NOT: madd.df
; TC37: call __muldf3
; TC37: call __adddf3
; TC49-LABEL: test_f64_contract_add:
; TC49: madd.df
; TC49-NOT: mul.df
; TC49-NOT: add.df
  %m = fmul contract double %a, %b
  %r = fadd contract double %m, %c
  ret double %r
}

define double @test_f64_contract_sub(double %a, double %b, double %c) {
; TC37-LABEL: test_f64_contract_sub:
; TC37-NOT: msub.df
; TC37: call __muldf3
; TC37: call __subdf3
; TC49-LABEL: test_f64_contract_sub:
; TC49: msub.df
; TC49-NOT: mul.df
; TC49-NOT: sub.df
  %m = fmul contract double %a, %b
  %r = fsub contract double %c, %m
  ret double %r
}

define double @test_f64_fmuladd(double %a, double %b, double %c) {
; TC37-LABEL: test_f64_fmuladd:
; TC37-NOT: madd.df
; TC37: call __muldf3
; TC37: call __adddf3
; TC49-LABEL: test_f64_fmuladd:
; TC49: madd.df
; TC49-NOT: mul.df
; TC49-NOT: add.df
  %r = call double @llvm.fmuladd.f64(double %a, double %b, double %c)
  ret double %r
}

define double @test_f64_no_contract(double %a, double %b, double %c) {
; TC49-LABEL: test_f64_no_contract:
; TC49: mul.df
; TC49: add.df
; TC49-NOT: madd.df
  %m = fmul double %a, %b
  %r = fadd double %m, %c
  ret double %r
}
