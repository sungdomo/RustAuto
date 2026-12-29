; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -filetype=asm %s -o - | %FileCheck %s

declare void @sink(i32)

; --- BR_CC signed GT/LE in-range boundaries (-17..14 -> -16..15 in simm5) ---

define void @br_sgt_min(i32 %x) {
; CHECK-LABEL: br_sgt_min:
; CHECK-NOT: movea -17
; CHECK: cmp -16, r6
; CHECK: blt .LBB
entry:
  %c = icmp sgt i32 %x, -17
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_sgt_max(i32 %x) {
; CHECK-LABEL: br_sgt_max:
; CHECK-NOT: mov 14
; CHECK: cmp 15, r6
; CHECK: blt .LBB
entry:
  %c = icmp sgt i32 %x, 14
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_sle_min(i32 %x) {
; CHECK-LABEL: br_sle_min:
; CHECK-NOT: movea -17
; CHECK: cmp -16, r6
; CHECK: bge .LBB
entry:
  %c = icmp sle i32 %x, -17
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_sle_max(i32 %x) {
; CHECK-LABEL: br_sle_max:
; CHECK-NOT: mov 14
; CHECK: cmp 15, r6
; CHECK: bge .LBB
entry:
  %c = icmp sle i32 %x, 14
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; --- BR_CC signed GT/LE out-of-range boundaries and INT32_MAX ---

define void @br_sgt_oob_lo(i32 %x) {
; CHECK-LABEL: br_sgt_oob_lo:
; CHECK: movea -17, r0, r[[R:[0-9]+]]
; CHECK: cmp r[[R]], r6
; CHECK: blt .LBB
entry:
  %c = icmp sgt i32 %x, -18
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_sgt_oob_hi(i32 %x) {
; CHECK-LABEL: br_sgt_oob_hi:
; CHECK: movea 16, r0, r[[R:[0-9]+]]
; CHECK: cmp r[[R]], r6
; CHECK: blt .LBB
entry:
  %c = icmp sgt i32 %x, 15
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_sle_oob_lo(i32 %x) {
; CHECK-LABEL: br_sle_oob_lo:
; CHECK: movea -18, r0, r[[R:[0-9]+]]
; CHECK: cmp r6, r[[R]]
; CHECK: blt .LBB
entry:
  %c = icmp sle i32 %x, -18
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_sle_oob_hi(i32 %x) {
; CHECK-LABEL: br_sle_oob_hi:
; CHECK: mov 15, r[[R:[0-9]+]]
; CHECK: cmp r6, r[[R]]
; CHECK: blt .LBB
entry:
  %c = icmp sle i32 %x, 15
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_sgt_int32_max(i32 %x) {
; CHECK-LABEL: br_sgt_int32_max:
; CHECK: mov 2147483647, r[[R:[0-9]+]]
; CHECK: cmp r6, r[[R]]
; CHECK: bge .LBB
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

define void @br_sle_int32_max(i32 %x) {
; CHECK-LABEL: br_sle_int32_max:
; CHECK: mov 2147483647, r[[R:[0-9]+]]
; CHECK: cmp r6, r[[R]]
; CHECK: blt .LBB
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

; --- BR_CC unsigned GT/LE in-range boundaries (0..14 -> 1..15 in uimm4/simm5) ---

define void @br_ugt_zero(i32 %x) {
; CHECK-LABEL: br_ugt_zero:
; CHECK: cmp 0, r6
; CHECK: be .LBB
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

define void @br_ugt_one(i32 %x) {
; CHECK-LABEL: br_ugt_one:
; CHECK-NOT: mov 1, r7
; CHECK: cmp 2, r6
; CHECK: bl .LBB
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

define void @br_ugt_max(i32 %x) {
; CHECK-LABEL: br_ugt_max:
; CHECK-NOT: mov 14
; CHECK: cmp 15, r6
; CHECK: bl .LBB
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

define void @br_ule_zero(i32 %x) {
; CHECK-LABEL: br_ule_zero:
; CHECK: cmp 0, r6
; CHECK: bne .LBB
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

define void @br_ule_one(i32 %x) {
; CHECK-LABEL: br_ule_one:
; CHECK-NOT: mov 1, r7
; CHECK: cmp 2, r6
; CHECK: bnl .LBB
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

define void @br_ule_max(i32 %x) {
; CHECK-LABEL: br_ule_max:
; CHECK-NOT: mov 14
; CHECK: cmp 15, r6
; CHECK: bnl .LBB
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

; --- BR_CC unsigned GT/LE out-of-range (15 -> 16 must NOT fold to simm5) and UINT32_MAX ---

define void @br_ugt_oob(i32 %x) {
; CHECK-LABEL: br_ugt_oob:
; CHECK: movea 16, r0, r[[R:[0-9]+]]
; CHECK: cmp r[[R]], r6
; CHECK: bl .LBB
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

define void @br_ule_oob(i32 %x) {
; CHECK-LABEL: br_ule_oob:
; CHECK: mov 15, r[[R:[0-9]+]]
; CHECK: cmp r6, r[[R]]
; CHECK: bl .LBB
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

define void @br_ugt_uint32_max(i32 %x) {
; CHECK-LABEL: br_ugt_uint32_max:
; CHECK: mov -1, r[[R:[0-9]+]]
; CHECK: cmp r6, r[[R]]
; CHECK: bnl .LBB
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

define void @br_ule_uint32_max(i32 %x) {
; CHECK-LABEL: br_ule_uint32_max:
; CHECK: mov -1, r[[R:[0-9]+]]
; CHECK: cmp r6, r[[R]]
; CHECK: bl .LBB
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

; --- SETCC signed/unsigned GT/LE ---

define i32 @setcc_sgt_min(i32 %x) {
; CHECK-LABEL: setcc_sgt_min:
; CHECK-NOT: movea
; CHECK: cmp -16, r6
; CHECK: setf ge, r10
; CHECK: jmp [r31]
  %c = icmp sgt i32 %x, -17
  %r = zext i1 %c to i32
  ret i32 %r
}

define i32 @setcc_sgt_max(i32 %x) {
; CHECK-LABEL: setcc_sgt_max:
; CHECK-NOT: mov
; CHECK: cmp 15, r6
; CHECK: setf ge, r10
; CHECK: jmp [r31]
  %c = icmp sgt i32 %x, 14
  %r = zext i1 %c to i32
  ret i32 %r
}

define i32 @setcc_sgt_oob_hi(i32 %x) {
; CHECK-LABEL: setcc_sgt_oob_hi:
; CHECK: mov 15, r[[R:[0-9]+]]
; CHECK: cmp r6, r[[R]]
; CHECK: setf lt, r10
; CHECK: jmp [r31]
  %c = icmp sgt i32 %x, 15
  %r = zext i1 %c to i32
  ret i32 %r
}

define i32 @setcc_sle_min(i32 %x) {
; CHECK-LABEL: setcc_sle_min:
; CHECK-NOT: movea
; CHECK: cmp -16, r6
; CHECK: setf lt, r10
; CHECK: jmp [r31]
  %c = icmp sle i32 %x, -17
  %r = zext i1 %c to i32
  ret i32 %r
}

define i32 @setcc_sle_max(i32 %x) {
; CHECK-LABEL: setcc_sle_max:
; CHECK-NOT: mov
; CHECK: cmp 15, r6
; CHECK: setf lt, r10
; CHECK: jmp [r31]
  %c = icmp sle i32 %x, 14
  %r = zext i1 %c to i32
  ret i32 %r
}

define i32 @setcc_ugt_max(i32 %x) {
; CHECK-LABEL: setcc_ugt_max:
; CHECK-NOT: mov
; CHECK: cmp 15, r6
; CHECK: setf nc, r10
; CHECK: jmp [r31]
  %c = icmp ugt i32 %x, 14
  %r = zext i1 %c to i32
  ret i32 %r
}

define i32 @setcc_ugt_oob(i32 %x) {
; CHECK-LABEL: setcc_ugt_oob:
; CHECK: mov 15, r[[R:[0-9]+]]
; CHECK: cmp r6, r[[R]]
; CHECK: setf c, r10
; CHECK: jmp [r31]
  %c = icmp ugt i32 %x, 15
  %r = zext i1 %c to i32
  ret i32 %r
}

define i32 @setcc_ule_max(i32 %x) {
; CHECK-LABEL: setcc_ule_max:
; CHECK-NOT: mov
; CHECK: cmp 15, r6
; CHECK: setf c, r10
; CHECK: jmp [r31]
  %c = icmp ule i32 %x, 14
  %r = zext i1 %c to i32
  ret i32 %r
}

define i32 @setcc_ule_oob(i32 %x) {
; CHECK-LABEL: setcc_ule_oob:
; CHECK: movea 16, r0, r[[R:[0-9]+]]
; CHECK: cmp r[[R]], r6
; CHECK: setf c, r10
; CHECK: jmp [r31]
  %c = icmp ule i32 %x, 15
  %r = zext i1 %c to i32
  ret i32 %r
}

; --- SELECT_CC signed/unsigned GT/LE ---

define i32 @select_sgt_min(i32 %x, i32 %t, i32 %f) {
; CHECK-LABEL: select_sgt_min:
; CHECK-NOT: movea
; CHECK: cmp -16, r6
; CHECK: cmov ge, r7, r8, r10
; CHECK: jmp [r31]
  %c = icmp sgt i32 %x, -17
  %r = select i1 %c, i32 %t, i32 %f
  ret i32 %r
}

define i32 @select_sgt_max(i32 %x, i32 %t, i32 %f) {
; CHECK-LABEL: select_sgt_max:
; CHECK-NOT: mov
; CHECK: cmp 15, r6
; CHECK: cmov ge, r7, r8, r10
; CHECK: jmp [r31]
  %c = icmp sgt i32 %x, 14
  %r = select i1 %c, i32 %t, i32 %f
  ret i32 %r
}

define i32 @select_sgt_oob_hi(i32 %x, i32 %t, i32 %f) {
; CHECK-LABEL: select_sgt_oob_hi:
; CHECK: mov 15, r[[R:[0-9]+]]
; CHECK: cmp r6, r[[R]]
; CHECK: cmov lt, r7, r8, r10
; CHECK: jmp [r31]
  %c = icmp sgt i32 %x, 15
  %r = select i1 %c, i32 %t, i32 %f
  ret i32 %r
}

define i32 @select_sle_max(i32 %x, i32 %t, i32 %f) {
; CHECK-LABEL: select_sle_max:
; CHECK-NOT: mov
; CHECK: cmp 15, r6
; CHECK: cmov lt, r7, r8, r10
; CHECK: jmp [r31]
  %c = icmp sle i32 %x, 14
  %r = select i1 %c, i32 %t, i32 %f
  ret i32 %r
}

define i32 @select_ugt_max(i32 %x, i32 %t, i32 %f) {
; CHECK-LABEL: select_ugt_max:
; CHECK-NOT: mov
; CHECK: cmp 15, r6
; CHECK: cmov nc, r7, r8, r10
; CHECK: jmp [r31]
  %c = icmp ugt i32 %x, 14
  %r = select i1 %c, i32 %t, i32 %f
  ret i32 %r
}

define i32 @select_ugt_oob(i32 %x, i32 %t, i32 %f) {
; CHECK-LABEL: select_ugt_oob:
; CHECK: mov 15, r[[R:[0-9]+]]
; CHECK: cmp r6, r[[R]]
; CHECK: cmov c, r7, r8, r10
; CHECK: jmp [r31]
  %c = icmp ugt i32 %x, 15
  %r = select i1 %c, i32 %t, i32 %f
  ret i32 %r
}

define i32 @select_ule_max(i32 %x, i32 %t, i32 %f) {
; CHECK-LABEL: select_ule_max:
; CHECK-NOT: mov
; CHECK: cmp 15, r6
; CHECK: cmov c, r7, r8, r10
; CHECK: jmp [r31]
  %c = icmp ule i32 %x, 14
  %r = select i1 %c, i32 %t, i32 %f
  ret i32 %r
}

; --- Non-constant register-register fallback ---

define i32 @setcc_sgt_rr(i32 %a, i32 %b) {
; CHECK-LABEL: setcc_sgt_rr:
; CHECK: cmp r6, r7
; CHECK: setf lt, r10
; CHECK: jmp [r31]
  %c = icmp sgt i32 %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}
