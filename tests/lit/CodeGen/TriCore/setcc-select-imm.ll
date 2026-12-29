; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 < %s | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 < %s | %FileCheck %s

; --- RC-format 9-bit immediate integer compares (in-range and boundary) ---

define i32 @cmp_eq_imm_min(i32 %x) {
  %c = icmp eq i32 %x, -256
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_eq_imm_min:
; CHECK: eq d2, d4, -256
; CHECK: ret

define i32 @cmp_eq_imm_max(i32 %x) {
  %c = icmp eq i32 %x, 255
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_eq_imm_max:
; CHECK: eq d2, d4, 255
; CHECK: ret

define i32 @cmp_ne_imm(i32 %x) {
  %c = icmp ne i32 %x, -17
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_ne_imm:
; CHECK: ne d2, d4, -17
; CHECK: ret

define i32 @cmp_slt_imm(i32 %x) {
  %c = icmp slt i32 %x, 255
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_slt_imm:
; CHECK: lt d2, d4, 255
; CHECK: ret

define i32 @cmp_sge_imm(i32 %x) {
  %c = icmp sge i32 %x, -256
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_sge_imm:
; CHECK-NOT: xor
; CHECK: ge d2, d4, -256
; CHECK: ret

define i32 @cmp_ult_imm_max(i32 %x) {
  %c = icmp ult i32 %x, 511
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_ult_imm_max:
; CHECK: lt.u d2, d4, 511
; CHECK: ret

define i32 @cmp_uge_imm_max(i32 %x) {
  %c = icmp uge i32 %x, 511
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_uge_imm_max:
; CHECK-NOT: xor
; CHECK: ge.u d2, d4, 511
; CHECK: ret

; --- Out-of-range immediate boundary fallbacks to RR compares ---

define i32 @cmp_eq_imm_oob_hi(i32 %x) {
  %c = icmp eq i32 %x, 256
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_eq_imm_oob_hi:
; CHECK: mov d{{[0-9]+}}, 256
; CHECK: eq d2, d4, d{{[0-9]+}}
; CHECK: ret

define i32 @cmp_sge_imm_oob_lo(i32 %x) {
  %c = icmp sge i32 %x, -257
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_sge_imm_oob_lo:
; CHECK: mov d{{[0-9]+}}, -258
; CHECK-NOT: xor
; CHECK: lt d2, d{{[0-9]+}}, d4
; CHECK: ret

define i32 @cmp_ult_imm_oob(i32 %x) {
  %c = icmp ult i32 %x, 512
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_ult_imm_oob:
; CHECK: mov d{{[0-9]+}}, 512
; CHECK: lt.u d2, d4, d{{[0-9]+}}
; CHECK: ret

define i32 @cmp_uge_imm_oob(i32 %x) {
  %c = icmp uge i32 %x, 512
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_uge_imm_oob:
; CHECK: mov d{{[0-9]+}}, 511
; CHECK-NOT: xor
; CHECK: lt.u d2, d{{[0-9]+}}, d4
; CHECK: ret

; --- Direct RR ge/ge.u and swapped sle/ule without xor ---

define i32 @cmp_sge_rr(i32 %a, i32 %b) {
  %c = icmp sge i32 %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_sge_rr:
; CHECK-NOT: xor
; CHECK: ge d2, d4, d5
; CHECK: ret

define i32 @cmp_uge_rr(i32 %a, i32 %b) {
  %c = icmp uge i32 %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_uge_rr:
; CHECK-NOT: xor
; CHECK: ge.u d2, d4, d5
; CHECK: ret

define i32 @cmp_sle_rr(i32 %a, i32 %b) {
  %c = icmp sle i32 %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_sle_rr:
; CHECK-NOT: xor
; CHECK: ge d2, d5, d4
; CHECK: ret

define i32 @cmp_ule_rr(i32 %a, i32 %b) {
  %c = icmp ule i32 %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; CHECK-LABEL: cmp_ule_rr:
; CHECK-NOT: xor
; CHECK: ge.u d2, d5, d4
; CHECK: ret

; --- SELN folding for i32 and f32 selects ---

define i32 @select_i32_eq_zero(i32 %cond, i32 %tval, i32 %fval) {
  %c = icmp eq i32 %cond, 0
  %r = select i1 %c, i32 %tval, i32 %fval
  ret i32 %r
}

; CHECK-LABEL: select_i32_eq_zero:
; CHECK-NOT: eq d
; CHECK: seln d2, d4, d5, d6
; CHECK: ret

define i32 @select_i32_xor_bool_arg(i1 zeroext %cond, i32 %tval, i32 %fval) {
  %inv = xor i1 %cond, true
  %r = select i1 %inv, i32 %tval, i32 %fval
  ret i32 %r
}

; CHECK-LABEL: select_i32_xor_bool_arg:
; CHECK-NOT: xor d
; CHECK: sel d2, d4, d6, d5
; CHECK: ret

define float @select_f32_eq_zero(i32 %cond, float %tval, float %fval) {
  %c = icmp eq i32 %cond, 0
  %r = select i1 %c, float %tval, float %fval
  ret float %r
}

; CHECK-LABEL: select_f32_eq_zero:
; CHECK-NOT: eq d
; CHECK: seln d2, d4, d5, d6
; CHECK: ret

define float @select_f32_xor_bool_arg(i1 zeroext %cond, float %tval, float %fval) {
  %inv = xor i1 %cond, true
  %r = select i1 %inv, float %tval, float %fval
  ret float %r
}

; CHECK-LABEL: select_f32_xor_bool_arg:
; CHECK-NOT: xor d
; CHECK: sel d2, d4, d6, d5
; CHECK: ret

; Guard: xor x, 1 on a non-boolean i32 must NOT fold to seln x, tval, fval
; (e.g. x = 2 => (2 ^ 1) = 3 != 0 selects tval, whereas seln 2 selects fval).
define i32 @select_i32_non_bool_xor_no_seln(i32 %x, i32 %tval, i32 %fval) {
  %y = xor i32 %x, 1
  %c = icmp ne i32 %y, 0
  %r = select i1 %c, i32 %tval, i32 %fval
  ret i32 %r
}

; CHECK-LABEL: select_i32_non_bool_xor_no_seln:
; CHECK-NOT: seln d2, d4, d5, d6
; CHECK: ne d{{[0-9]+}}, d4, 1
; CHECK: sel d2, d{{[0-9]+}}, d5, d6
; CHECK: ret
