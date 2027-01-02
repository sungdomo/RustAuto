; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g3m -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s

; === BINS32 positive cases ===

define i32 @bins_pos0_w8(i32 %dst, i32 %val) {
; CHECK-LABEL: bins_pos0_w8:
; CHECK:       bins r{{[0-9]+}}, 0, 8, r{{[0-9]+}}
; CHECK:       jmp [r31]
  %k = and i32 %dst, -256
  %v = and i32 %val, 255
  %r = or i32 %k, %v
  ret i32 %r
}

define i32 @bins_pos0_w8_commuted(i32 %dst, i32 %val) {
; CHECK-LABEL: bins_pos0_w8_commuted:
; CHECK:       bins r{{[0-9]+}}, 0, 8, r{{[0-9]+}}
; CHECK:       jmp [r31]
  %k = and i32 %dst, -256
  %v = and i32 %val, 255
  %r = or i32 %v, %k
  ret i32 %r
}

define i32 @bins_mid_shl_and(i32 %dst, i32 %val) {
; CHECK-LABEL: bins_mid_shl_and:
; CHECK:       bins r{{[0-9]+}}, 4, 8, r{{[0-9]+}}
; CHECK:       jmp [r31]
  %k = and i32 %dst, -4081
  %s = shl i32 %val, 4
  %v = and i32 %s, 4080
  %r = or i32 %k, %v
  ret i32 %r
}

define i32 @bins_mid_and_shl(i32 %dst, i32 %val) {
; CHECK-LABEL: bins_mid_and_shl:
; CHECK:       bins r{{[0-9]+}}, 12, 6, r{{[0-9]+}}
; CHECK:       jmp [r31]
  %k = and i32 %dst, -258049
  %m = and i32 %val, 63
  %s = shl i32 %m, 12
  %r = or i32 %k, %s
  ret i32 %r
}

define i32 @bins_top_w8(i32 %dst, i32 %val) {
; CHECK-LABEL: bins_top_w8:
; CHECK:       bins r{{[0-9]+}}, 24, 8, r{{[0-9]+}}
; CHECK:       jmp [r31]
  %k = and i32 %dst, 16777215
  %s = shl i32 %val, 24
  %r = or i32 %k, %s
  ret i32 %r
}

define i32 @bins_top_w8_commuted(i32 %dst, i32 %val) {
; CHECK-LABEL: bins_top_w8_commuted:
; CHECK:       bins r{{[0-9]+}}, 24, 8, r{{[0-9]+}}
; CHECK:       jmp [r31]
  %k = and i32 %dst, 16777215
  %s = shl i32 %val, 24
  %r = or i32 %s, %k
  ret i32 %r
}

; === Preserved RH850 top-bit ISD::AND non-matching case ===
; When Pos + Width == 32 and the shifted source is an ISD::AND with a mask
; different from (FieldMask >> Pos), RH850 intentionally passes
; AllowTopBitAndFallback=false and does not emit BINS32.
define i32 @top_and_nonmatching_mask(i32 %dst, i32 %val) {
; CHECK-LABEL: top_and_nonmatching_mask:
; CHECK-NOT:   bins
; CHECK:       andi 85, r7, r7
; CHECK:       shl 24, r7
; CHECK:       or r7, r6
; CHECK:       jmp [r31]
  %k = and i32 %dst, 16777215
  %m = and i32 %val, 85
  %s = shl i32 %m, 24
  %r = or i32 %k, %s
  ret i32 %r
}
