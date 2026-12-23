; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -filetype=asm %s -o - | FileCheck %s

; Regression test: RH850TargetLowering::getSetCCResultType must return a vector
; integer type for vector SETCC when FXU SIMD (v4i32/v4f32) is enabled.

; CHECK-LABEL: fxu_v4i32_icmp:
; CHECK: jmp [r31]
define i1 @fxu_v4i32_icmp(i32 %x, i32 %y) {
  %v0 = insertelement <4 x i32> poison, i32 %x, i64 0
  %v1 = shufflevector <4 x i32> %v0, <4 x i32> poison, <4 x i32> zeroinitializer
  %v2 = add <4 x i32> %v1, <i32 0, i32 1, i32 2, i32 3>
  %y0 = insertelement <4 x i32> poison, i32 %y, i64 0
  %y1 = shufflevector <4 x i32> %y0, <4 x i32> poison, <4 x i32> zeroinitializer
  %c = icmp ult <4 x i32> %v2, %y1
  %e = extractelement <4 x i1> %c, i64 0
  ret i1 %e
}
