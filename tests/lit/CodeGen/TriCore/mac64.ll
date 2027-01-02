; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s

define i64 @smac64(i64 %acc, i32 %a, i32 %b) {
; CHECK-LABEL: smac64:
; CHECK:       madd e{{[0-9]+}}, e{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK:       ret
  %sa = sext i32 %a to i64
  %sb = sext i32 %b to i64
  %prod = mul nsw i64 %sa, %sb
  %res = add i64 %acc, %prod
  ret i64 %res
}

define i64 @smac64_commuted(i64 %acc, i32 %a, i32 %b) {
; CHECK-LABEL: smac64_commuted:
; CHECK:       madd e{{[0-9]+}}, e{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK:       ret
  %sa = sext i32 %a to i64
  %sb = sext i32 %b to i64
  %prod = mul nsw i64 %sa, %sb
  %res = add i64 %prod, %acc
  ret i64 %res
}

define i64 @umac64(i64 %acc, i32 %a, i32 %b) {
; CHECK-LABEL: umac64:
; CHECK:       madd.u e{{[0-9]+}}, e{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK:       ret
  %za = zext i32 %a to i64
  %zb = zext i32 %b to i64
  %prod = mul nuw i64 %za, %zb
  %res = add i64 %acc, %prod
  ret i64 %res
}

define i64 @smsub64(i64 %acc, i32 %a, i32 %b) {
; CHECK-LABEL: smsub64:
; CHECK:       msub e{{[0-9]+}}, e{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK:       ret
  %sa = sext i32 %a to i64
  %sb = sext i32 %b to i64
  %prod = mul nsw i64 %sa, %sb
  %res = sub i64 %acc, %prod
  ret i64 %res
}

define i64 @umsub64(i64 %acc, i32 %a, i32 %b) {
; CHECK-LABEL: umsub64:
; CHECK:       msub.u e{{[0-9]+}}, e{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK:       ret
  %za = zext i32 %a to i64
  %zb = zext i32 %b to i64
  %prod = mul nuw i64 %za, %zb
  %res = sub i64 %acc, %prod
  ret i64 %res
}
