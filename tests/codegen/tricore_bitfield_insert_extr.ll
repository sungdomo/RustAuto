target datalayout = "e-m:e-p:32:32-i64:32-n32-S64"
target triple = "tricore-unknown-none-eabi"

; === INSERT32_rri positive cases ===

define i32 @insert_pos0_w8(i32 %dst, i32 %val) {
entry:
  %k = and i32 %dst, -256
  %v = and i32 %val, 255
  %r = or i32 %k, %v
  ret i32 %r
}

define i32 @insert_pos0_w8_commuted(i32 %dst, i32 %val) {
entry:
  %k = and i32 %dst, -256
  %v = and i32 %val, 255
  %r = or i32 %v, %k
  ret i32 %r
}

define i32 @insert_pos0_w1(i32 %dst, i32 %val) {
entry:
  %k = and i32 %dst, -2
  %v = and i32 %val, 1
  %r = or i32 %k, %v
  ret i32 %r
}

define i32 @insert_pos0_w31(i32 %dst, i32 %val) {
entry:
  %k = and i32 %dst, -2147483648
  %v = and i32 %val, 2147483647
  %r = or i32 %k, %v
  ret i32 %r
}

define i32 @insert_mid_shl_and(i32 %dst, i32 %val) {
entry:
  %k = and i32 %dst, -4081
  %s = shl i32 %val, 4
  %v = and i32 %s, 4080
  %r = or i32 %k, %v
  ret i32 %r
}

define i32 @insert_mid_and_shl(i32 %dst, i32 %val) {
entry:
  %k = and i32 %dst, -258049
  %m = and i32 %val, 63
  %s = shl i32 %m, 12
  %r = or i32 %k, %s
  ret i32 %r
}

define i32 @insert_mid_commuted(i32 %dst, i32 %val) {
entry:
  %k = and i32 %dst, -261889
  %m = and i32 %val, 1023
  %s = shl i32 %m, 8
  %r = or i32 %s, %k
  ret i32 %r
}

define i32 @insert_top_w8(i32 %dst, i32 %val) {
entry:
  %k = and i32 %dst, 16777215
  %s = shl i32 %val, 24
  %r = or i32 %k, %s
  ret i32 %r
}

define i32 @insert_top_w8_commuted(i32 %dst, i32 %val) {
entry:
  %k = and i32 %dst, 16777215
  %s = shl i32 %val, 24
  %r = or i32 %s, %k
  ret i32 %r
}

define i32 @insert_top_w1(i32 %dst, i32 %val) {
entry:
  %k = and i32 %dst, 2147483647
  %s = shl i32 %val, 31
  %r = or i32 %k, %s
  ret i32 %r
}

define i32 @insert_top_w31(i32 %dst, i32 %val) {
entry:
  %k = and i32 %dst, 1
  %s = shl i32 %val, 1
  %r = or i32 %k, %s
  ret i32 %r
}

; === EXTR32_ri positive cases ===

define i32 @extr_pos0_w5(i32 %x) {
entry:
  %s = shl i32 %x, 27
  %r = ashr i32 %s, 27
  ret i32 %r
}

define i32 @extr_pos0_w2(i32 %x) {
entry:
  %s = shl i32 %x, 30
  %r = ashr i32 %s, 30
  ret i32 %r
}

define i32 @extr_pos0_w31(i32 %x) {
entry:
  %s = shl i32 %x, 1
  %r = ashr i32 %s, 1
  ret i32 %r
}

define i32 @extr_pos0_w8_sext(i32 %x) {
entry:
  %s = shl i32 %x, 24
  %r = ashr i32 %s, 24
  ret i32 %r
}

define i32 @extr_pos0_w16_sext(i32 %x) {
entry:
  %s = shl i32 %x, 16
  %r = ashr i32 %s, 16
  ret i32 %r
}

define i32 @extr_mid_p4_w8(i32 %x) {
entry:
  %s = shl i32 %x, 20
  %r = ashr i32 %s, 24
  ret i32 %r
}

define i32 @extr_mid_p15_w1(i32 %x) {
entry:
  %s = shl i32 %x, 16
  %r = ashr i32 %s, 31
  ret i32 %r
}

define i32 @extr_high_p23_w8(i32 %x) {
entry:
  %s = shl i32 %x, 1
  %r = ashr i32 %s, 24
  ret i32 %r
}

define i32 @extr_high_p30_w1(i32 %x) {
entry:
  %s = shl i32 %x, 1
  %r = ashr i32 %s, 31
  ret i32 %r
}

; === EXTRU32_ri regression check ===

define i32 @extru_mid_p4_w8(i32 %x) {
entry:
  %s = lshr i32 %x, 4
  %r = and i32 %s, 255
  ret i32 %r
}

; === Negative / fallback cases ===

define i32 @neg_insert_noncontiguous(i32 %dst, i32 %val) {
entry:
  %k = and i32 %dst, -15728881
  %v = and i32 %val, 15728880
  %r = or i32 %k, %v
  ret i32 %r
}

define i32 @neg_insert_var_shift(i32 %dst, i32 %val, i32 %sh) {
entry:
  %k = and i32 %dst, -4081
  %m = and i32 %val, 255
  %s = shl i32 %m, %sh
  %r = or i32 %k, %s
  ret i32 %r
}

define i32 @neg_sra_bare(i32 %x) {
entry:
  %r = ashr i32 %x, 24
  ret i32 %r
}

define i32 @neg_sra_shl_gt_sra(i32 %x) {
entry:
  %s = shl i32 %x, 20
  %r = ashr i32 %s, 16
  ret i32 %r
}

define i32 @neg_sra_var_shift(i32 %x, i32 %sh) {
entry:
  %s = shl i32 %x, 8
  %r = ashr i32 %s, %sh
  ret i32 %r
}
