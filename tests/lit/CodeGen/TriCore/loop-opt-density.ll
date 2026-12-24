; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 < %s | %FileCheck %s

; Verify:
;   1. Post-inc load promotion (`ld.w dN, [aN+]`)
;   2. Hardware `loop aN, ...` lowering
;   3. Omission of redundant epilogue SP restore (CSA `ret` restores A10)
;   4. Large-frame BOL `lea`/`ld.w`/`st.w` lowering

define i32 @dot32(ptr %a, ptr %b) {
; CHECK-LABEL: dot32:
; CHECK: ld.w d{{[0-9]+}}, [a{{[0-9]+}}+]
; CHECK: ld.w d{{[0-9]+}}, [a{{[0-9]+}}+]
; CHECK: loop a{{[0-9]+}},
; CHECK-NOT: lea a10, [a10]
; CHECK: ret
entry:
  br label %loop

loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]
  %pa = getelementptr inbounds i32, ptr %a, i32 %i
  %pb = getelementptr inbounds i32, ptr %b, i32 %i
  %va = load i32, ptr %pa, align 4
  %vb = load i32, ptr %pb, align 4
  %p = mul nsw i32 %va, %vb
  %acc.next = add nsw i32 %acc, %p
  %next = add nuw nsw i32 %i, 1
  %cond = icmp eq i32 %next, 32
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}

define i32 @big_frame(i32 %x) {
; CHECK-LABEL: big_frame:
; CHECK: lea a10, [a10]-1600
; CHECK-NOT: lea a3,
; CHECK-NOT: lea a10, [a10]1600
; CHECK: ret
entry:
  %buf = alloca [400 x i32], align 4
  %p = getelementptr inbounds i32, ptr %buf, i32 300
  store volatile i32 %x, ptr %p, align 4
  %v = load volatile i32, ptr %p, align 4
  ret i32 %v
}
