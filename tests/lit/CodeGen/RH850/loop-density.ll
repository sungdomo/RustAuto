; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 < %s | %FileCheck %s

; Verify:
;   1. RH850 `loop rN, .LBB...` lowering on a counted loop
;   2. 16-bit `mov` compression for small constants

declare void @sink(i32)

define i32 @sum16(ptr %p) {
; CHECK-LABEL: sum16:
; CHECK: loop r{{[0-9]+}},
entry:
  br label %loop

loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]
  %v = load volatile i32, ptr %p, align 4
  %acc.next = add i32 %acc, %v
  %next = add nuw nsw i32 %i, 1
  %cond = icmp eq i32 %next, 16
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}

define void @small_const() {
; CHECK-LABEL: small_const:
; CHECK: mov 7, r6
; CHECK-NOT: movea 7, r0, r6
entry:
  call void @sink(i32 7)
  ret void
}
