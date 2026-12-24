; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 < %s | %FileCheck %s --check-prefix=O2
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O1 < %s | %FileCheck %s --check-prefix=O1

define i32 @sum_fixed_loop(ptr %p) {
entry:
  br label %loop

loop:
  %i = phi i32 [ 0, %entry ], [ %inc, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %add, %loop ]
  %gep = getelementptr inbounds i32, ptr %p, i32 %i
  %v = load i32, ptr %gep, align 4
  %add = add i32 %acc, %v
  %inc = add i32 %i, 1
  %cmp = icmp eq i32 %inc, 16
  br i1 %cmp, label %exit, label %loop

exit:
  ret i32 %add
}

; O2-LABEL: sum_fixed_loop:
; O2-NOT: add d{{[0-9]+}}, 0
; O2: loop
; O1-LABEL: sum_fixed_loop:
; O1-NOT: add d{{[0-9]+}}, 0
; O1: loop

define i32 @sel_const_zero(i32 %c, i32 %x, i32 %y) minsize optsize {
  %b = icmp ne i32 %c, 0
  %r = select i1 %b, i32 %x, i32 %y
  ret i32 %r
}

; O2-LABEL: sel_const_zero:
; O2: ret
