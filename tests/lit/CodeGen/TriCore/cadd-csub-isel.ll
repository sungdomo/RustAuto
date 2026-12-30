; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs < %s | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -verify-machineinstrs < %s | %FileCheck %s

; --- Basic 32-bit cadd / caddn / csub / csubn ---

define i32 @cadd_basic(i1 zeroext %cond, i32 %x, i32 %y) {
  %sum = add i32 %x, %y
  %r = select i1 %cond, i32 %sum, i32 %x
  ret i32 %r
}

; CHECK-LABEL: cadd_basic:
; CHECK-NOT: add d
; CHECK-NOT: sel
; CHECK: cadd d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @cadd_commuted(i1 zeroext %cond, i32 %x, i32 %y) {
  %sum = add i32 %y, %x
  %r = select i1 %cond, i32 %sum, i32 %x
  ret i32 %r
}

; CHECK-LABEL: cadd_commuted:
; CHECK-NOT: add d
; CHECK-NOT: sel
; CHECK: cadd d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @caddn_basic(i1 zeroext %cond, i32 %x, i32 %y) {
  %sum = add i32 %x, %y
  %r = select i1 %cond, i32 %x, i32 %sum
  ret i32 %r
}

; CHECK-LABEL: caddn_basic:
; CHECK-NOT: add d
; CHECK-NOT: sel
; CHECK: caddn d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @caddn_commuted(i1 zeroext %cond, i32 %x, i32 %y) {
  %sum = add i32 %y, %x
  %r = select i1 %cond, i32 %x, i32 %sum
  ret i32 %r
}

; CHECK-LABEL: caddn_commuted:
; CHECK-NOT: add d
; CHECK-NOT: sel
; CHECK: caddn d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @csub_basic(i1 zeroext %cond, i32 %x, i32 %y) {
  %diff = sub i32 %x, %y
  %r = select i1 %cond, i32 %diff, i32 %x
  ret i32 %r
}

; CHECK-LABEL: csub_basic:
; CHECK-NOT: sub d
; CHECK-NOT: sel
; CHECK: csub d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @csubn_basic(i1 zeroext %cond, i32 %x, i32 %y) {
  %diff = sub i32 %x, %y
  %r = select i1 %cond, i32 %x, i32 %diff
  ret i32 %r
}

; CHECK-LABEL: csubn_basic:
; CHECK-NOT: sub d
; CHECK-NOT: sel
; CHECK: csubn d2, d4, d5, d6
; CHECK-NEXT: ret

; --- Condition folding: icmp ne 0 ---

define i32 @cadd_ne_zero(i32 %cond, i32 %x, i32 %y) {
  %c = icmp ne i32 %cond, 0
  %sum = add i32 %x, %y
  %r = select i1 %c, i32 %sum, i32 %x
  ret i32 %r
}

; CHECK-LABEL: cadd_ne_zero:
; CHECK-NOT: ne d
; CHECK-NOT: add d
; CHECK-NOT: sel
; CHECK: cadd d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @caddn_ne_zero(i32 %cond, i32 %x, i32 %y) {
  %c = icmp ne i32 %cond, 0
  %sum = add i32 %y, %x
  %r = select i1 %c, i32 %x, i32 %sum
  ret i32 %r
}

; CHECK-LABEL: caddn_ne_zero:
; CHECK-NOT: ne d
; CHECK-NOT: add d
; CHECK-NOT: sel
; CHECK: caddn d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @csub_ne_zero(i32 %cond, i32 %x, i32 %y) {
  %c = icmp ne i32 %cond, 0
  %diff = sub i32 %x, %y
  %r = select i1 %c, i32 %diff, i32 %x
  ret i32 %r
}

; CHECK-LABEL: csub_ne_zero:
; CHECK-NOT: ne d
; CHECK-NOT: sub d
; CHECK-NOT: sel
; CHECK: csub d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @csubn_ne_zero(i32 %cond, i32 %x, i32 %y) {
  %c = icmp ne i32 %cond, 0
  %diff = sub i32 %x, %y
  %r = select i1 %c, i32 %x, i32 %diff
  ret i32 %r
}

; CHECK-LABEL: csubn_ne_zero:
; CHECK-NOT: ne d
; CHECK-NOT: sub d
; CHECK-NOT: sel
; CHECK: csubn d2, d4, d5, d6
; CHECK-NEXT: ret

; --- Condition folding: inverted icmp eq 0 ---

define i32 @cadd_eq_zero(i32 %cond, i32 %x, i32 %y) {
  %c = icmp eq i32 %cond, 0
  %sum = add i32 %x, %y
  %r = select i1 %c, i32 %sum, i32 %x
  ret i32 %r
}

; CHECK-LABEL: cadd_eq_zero:
; CHECK-NOT: eq d
; CHECK-NOT: add d
; CHECK-NOT: sel
; CHECK: caddn d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @caddn_eq_zero(i32 %cond, i32 %x, i32 %y) {
  %c = icmp eq i32 %cond, 0
  %sum = add i32 %y, %x
  %r = select i1 %c, i32 %x, i32 %sum
  ret i32 %r
}

; CHECK-LABEL: caddn_eq_zero:
; CHECK-NOT: eq d
; CHECK-NOT: add d
; CHECK-NOT: sel
; CHECK: cadd d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @csub_eq_zero(i32 %cond, i32 %x, i32 %y) {
  %c = icmp eq i32 %cond, 0
  %diff = sub i32 %x, %y
  %r = select i1 %c, i32 %diff, i32 %x
  ret i32 %r
}

; CHECK-LABEL: csub_eq_zero:
; CHECK-NOT: eq d
; CHECK-NOT: sub d
; CHECK-NOT: sel
; CHECK: csubn d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @csubn_eq_zero(i32 %cond, i32 %x, i32 %y) {
  %c = icmp eq i32 %cond, 0
  %diff = sub i32 %x, %y
  %r = select i1 %c, i32 %x, i32 %diff
  ret i32 %r
}

; CHECK-LABEL: csubn_eq_zero:
; CHECK-NOT: eq d
; CHECK-NOT: sub d
; CHECK-NOT: sel
; CHECK: csub d2, d4, d5, d6
; CHECK-NEXT: ret

; --- Condition folding: inverted xor i1 true ---

define i32 @cadd_xor_bool(i1 zeroext %cond, i32 %x, i32 %y) {
  %inv = xor i1 %cond, true
  %sum = add i32 %x, %y
  %r = select i1 %inv, i32 %sum, i32 %x
  ret i32 %r
}

; CHECK-LABEL: cadd_xor_bool:
; CHECK-NOT: xor d
; CHECK-NOT: add d
; CHECK-NOT: sel
; CHECK: caddn d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @caddn_xor_bool(i1 zeroext %cond, i32 %x, i32 %y) {
  %inv = xor i1 %cond, true
  %sum = add i32 %x, %y
  %r = select i1 %inv, i32 %x, i32 %sum
  ret i32 %r
}

; CHECK-LABEL: caddn_xor_bool:
; CHECK-NOT: xor d
; CHECK-NOT: add d
; CHECK-NOT: sel
; CHECK: cadd d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @csub_xor_bool(i1 zeroext %cond, i32 %x, i32 %y) {
  %inv = xor i1 %cond, true
  %diff = sub i32 %x, %y
  %r = select i1 %inv, i32 %diff, i32 %x
  ret i32 %r
}

; CHECK-LABEL: csub_xor_bool:
; CHECK-NOT: xor d
; CHECK-NOT: sub d
; CHECK-NOT: sel
; CHECK: csubn d2, d4, d5, d6
; CHECK-NEXT: ret

define i32 @csubn_xor_bool(i1 zeroext %cond, i32 %x, i32 %y) {
  %inv = xor i1 %cond, true
  %diff = sub i32 %x, %y
  %r = select i1 %inv, i32 %x, i32 %diff
  ret i32 %r
}

; CHECK-LABEL: csubn_xor_bool:
; CHECK-NOT: xor d
; CHECK-NOT: sub d
; CHECK-NOT: sel
; CHECK: csub d2, d4, d5, d6
; CHECK-NEXT: ret

; --- Negative guard: non-commutative sub (y - x) must NOT match csub/csubn ---

define i32 @sub_noncomm_no_csub(i1 zeroext %cond, i32 %x, i32 %y) {
  %diff = sub i32 %y, %x
  %r = select i1 %cond, i32 %diff, i32 %x
  ret i32 %r
}

; CHECK-LABEL: sub_noncomm_no_csub:
; CHECK-NOT: csub d
; CHECK-NOT: csubn d
; CHECK: sub d{{[0-9]+}}, d6, d5
; CHECK: sel d2, d4, d{{[0-9]+}}, d5
; CHECK: ret

define i32 @sub_noncomm_no_csubn(i1 zeroext %cond, i32 %x, i32 %y) {
  %diff = sub i32 %y, %x
  %r = select i1 %cond, i32 %x, i32 %diff
  ret i32 %r
}

; CHECK-LABEL: sub_noncomm_no_csubn:
; CHECK-NOT: csub d
; CHECK-NOT: csubn d
; CHECK: sub d{{[0-9]+}}, d6, d5
; CHECK: sel d2, d4, d5, d{{[0-9]+}}
; CHECK: ret

; --- Negative guard: non-boolean xor i32 x, 1 must NOT fold into caddn ---

define i32 @non_bool_xor_no_caddn(i32 %x, i32 %a, i32 %b) {
  %y = xor i32 %x, 1
  %c = icmp ne i32 %y, 0
  %sum = add i32 %a, %b
  %r = select i1 %c, i32 %sum, i32 %a
  ret i32 %r
}

; CHECK-LABEL: non_bool_xor_no_caddn:
; CHECK-NOT: caddn d2, d4, d5, d6
; CHECK: ne d{{[0-9]+}}, d4, 1
; CHECK: cadd d2, d{{[0-9]+}}, d5, d6
; CHECK: ret

; --- 16-bit CADD16_ri / CADDN16_ri compression (-Oz / minsize optsize) ---

declare i32 @get_val()

define i32 @cadd16_compress_oz(i32 %a, i32 %b) minsize optsize {
  %x = call i32 @get_val()
  %c = icmp slt i32 %a, %b
  %sum = add i32 %x, 3
  %r = select i1 %c, i32 %sum, i32 %x
  ret i32 %r
}

; CHECK-LABEL: cadd16_compress_oz:
; CHECK: lt d15,
; CHECK-NOT: mov d{{[0-9]+}}, 3
; CHECK: cadd d2, d15, 3
; CHECK: ret

define i32 @caddn16_compress_oz(i32 %a, i32 %b) minsize optsize {
  %x = call i32 @get_val()
  %c = icmp slt i32 %a, %b
  %sum = add i32 %x, -5
  %r = select i1 %c, i32 %x, i32 %sum
  ret i32 %r
}

; CHECK-LABEL: caddn16_compress_oz:
; CHECK: lt d15,
; CHECK-NOT: mov d{{[0-9]+}}, -5
; CHECK: caddn d2, d15, -5
; CHECK: ret

define i32 @cadd_imm_oob_no_compress(i32 %a, i32 %b) minsize optsize {
  %x = call i32 @get_val()
  %c = icmp slt i32 %a, %b
  %sum = add i32 %x, 10
  %r = select i1 %c, i32 %sum, i32 %x
  ret i32 %r
}

; CHECK-LABEL: cadd_imm_oob_no_compress:
; CHECK: mov d{{[0-9]+}}, 10
; CHECK: cadd d2, d15, d2, d{{[0-9]+}}
; CHECK: ret

define i32 @cadd16_compress_max(i32 %a, i32 %b) minsize optsize {
  %x = call i32 @get_val()
  %c = icmp slt i32 %a, %b
  %sum = add i32 %x, 7
  %r = select i1 %c, i32 %sum, i32 %x
  ret i32 %r
}

; CHECK-LABEL: cadd16_compress_max:
; CHECK: lt d15,
; CHECK-NOT: mov d{{[0-9]+}}, 7
; CHECK: cadd d2, d15, 7
; CHECK: ret

define i32 @caddn16_compress_min(i32 %a, i32 %b) minsize optsize {
  %x = call i32 @get_val()
  %c = icmp slt i32 %a, %b
  %sum = add i32 %x, -8
  %r = select i1 %c, i32 %x, i32 %sum
  ret i32 %r
}

; CHECK-LABEL: caddn16_compress_min:
; CHECK: lt d15,
; CHECK-NOT: mov d{{[0-9]+}}, -8
; CHECK: caddn d2, d15, -8
; CHECK: ret

define i32 @cadd_imm_neg_oob_no_compress(i32 %a, i32 %b) minsize optsize {
  %x = call i32 @get_val()
  %c = icmp slt i32 %a, %b
  %sum = add i32 %x, -9
  %r = select i1 %c, i32 %sum, i32 %x
  ret i32 %r
}

; CHECK-LABEL: cadd_imm_neg_oob_no_compress:
; CHECK: mov d{{[0-9]+}}, -9
; CHECK: cadd d2, d15, d2, d{{[0-9]+}}
; CHECK: ret
