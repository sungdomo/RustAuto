; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 < %s | %FileCheck %s --check-prefix=O2
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O1 < %s | %FileCheck %s --check-prefix=O1

define i32 @sum_fixed_loop(ptr %p) minsize optsize {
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
; O2: loop
; O1-LABEL: sum_fixed_loop:
; O1: loop
