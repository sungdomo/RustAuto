; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 < %s | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 < %s | %FileCheck %s

declare void @sink(i32)

; --- Signed GT/LE in-range boundaries (-9..6 -> -8..7 in simm4) ---

define void @br_sgt_min(i32 %x) {
entry:
  %c = icmp sgt i32 %x, -9
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_sgt_min:
; CHECK-NOT: mov d{{[0-9]+}}, -9
; CHECK: jlt d4, -8, .LBB

define void @br_sgt_max(i32 %x) {
entry:
  %c = icmp sgt i32 %x, 6
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_sgt_max:
; CHECK-NOT: mov d{{[0-9]+}}, 6
; CHECK: jlt d4, 7, .LBB

define void @br_sle_min(i32 %x) {
entry:
  %c = icmp sle i32 %x, -9
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_sle_min:
; CHECK-NOT: mov d{{[0-9]+}}, -9
; CHECK: jge d4, -8, .LBB

define void @br_sle_max(i32 %x) {
entry:
  %c = icmp sle i32 %x, 6
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_sle_max:
; CHECK-NOT: mov d{{[0-9]+}}, 6
; CHECK: jge d4, 7, .LBB

; --- Signed GT/LE out-of-range boundaries and INT32_MAX ---

define void @br_sgt_oob_lo(i32 %x) {
entry:
  %c = icmp sgt i32 %x, -10
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_sgt_oob_lo:
; CHECK: mov d[[R:[0-9]+]], -9
; CHECK: jlt d4, d[[R]], .LBB

define void @br_sgt_oob_hi(i32 %x) {
entry:
  %c = icmp sgt i32 %x, 7
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_sgt_oob_hi:
; CHECK: mov d[[R:[0-9]+]], 8
; CHECK: jlt d4, d[[R]], .LBB

define void @br_sle_oob_lo(i32 %x) {
entry:
  %c = icmp sle i32 %x, -10
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_sle_oob_lo:
; CHECK: mov d[[R:[0-9]+]], -10
; CHECK: jlt d[[R]], d4, .LBB

define void @br_sle_oob_hi(i32 %x) {
entry:
  %c = icmp sle i32 %x, 7
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_sle_oob_hi:
; CHECK: mov d[[R:[0-9]+]], 7
; CHECK: jlt d[[R]], d4, .LBB

define void @br_sgt_int32_max(i32 %x) {
entry:
  %c = icmp sgt i32 %x, 2147483647
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_sgt_int32_max:
; CHECK: movh d[[R:[0-9]+]], 32768
; CHECK: add d[[R]], -1
; CHECK: jge d[[R]], d4, .LBB

define void @br_sle_int32_max(i32 %x) {
entry:
  %c = icmp sle i32 %x, 2147483647
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_sle_int32_max:
; CHECK: movh d[[R:[0-9]+]], 32768
; CHECK: add d[[R]], -1
; CHECK: jlt d[[R]], d4, .LBB

; --- Unsigned GT/LE in-range boundaries (0..14 -> 1..15 in uimm4) ---

define void @br_ugt_zero(i32 %x) {
entry:
  %c = icmp ugt i32 %x, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_ugt_zero:
; CHECK: jz d4, .LBB

define void @br_ugt_one(i32 %x) {
entry:
  %c = icmp ugt i32 %x, 1
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_ugt_one:
; CHECK-NOT: mov d{{[0-9]+}}, 1
; CHECK: jlt.u d4, 2, .LBB

define void @br_ugt_max(i32 %x) {
entry:
  %c = icmp ugt i32 %x, 14
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_ugt_max:
; CHECK-NOT: mov d{{[0-9]+}}, 14
; CHECK: jlt.u d4, 15, .LBB

define void @br_ule_zero(i32 %x) {
entry:
  %c = icmp ule i32 %x, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_ule_zero:
; CHECK: jnz d4, .LBB

define void @br_ule_one(i32 %x) {
entry:
  %c = icmp ule i32 %x, 1
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_ule_one:
; CHECK-NOT: mov d{{[0-9]+}}, 1
; CHECK: jge.u d4, 2, .LBB

define void @br_ule_max(i32 %x) {
entry:
  %c = icmp ule i32 %x, 14
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_ule_max:
; CHECK-NOT: mov d{{[0-9]+}}, 14
; CHECK: jge.u d4, 15, .LBB

; --- Unsigned GT/LE out-of-range boundaries and UINT32_MAX ---

define void @br_ugt_oob(i32 %x) {
entry:
  %c = icmp ugt i32 %x, 15
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_ugt_oob:
; CHECK: mov d[[R:[0-9]+]], 16
; CHECK: jlt.u d4, d[[R]], .LBB

define void @br_ule_oob(i32 %x) {
entry:
  %c = icmp ule i32 %x, 15
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_ule_oob:
; CHECK: mov d[[R:[0-9]+]], 15
; CHECK: jlt.u d[[R]], d4, .LBB

define void @br_ugt_uint32_max(i32 %x) {
entry:
  %c = icmp ugt i32 %x, -1
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_ugt_uint32_max:
; CHECK: mov d[[R:[0-9]+]], -1
; CHECK: jge.u d[[R]], d4, .LBB

define void @br_ule_uint32_max(i32 %x) {
entry:
  %c = icmp ule i32 %x, -1
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_ule_uint32_max:
; CHECK: mov d[[R:[0-9]+]], -1
; CHECK: jlt.u d[[R]], d4, .LBB

; --- Non-constant register-register fallback ---

define void @br_sgt_rr(i32 %a, i32 %b) {
entry:
  %c = icmp sgt i32 %a, %b
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; CHECK-LABEL: br_sgt_rr:
; CHECK: jge d5, d4, .LBB
