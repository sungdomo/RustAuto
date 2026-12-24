; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -filetype=asm %s -o - | %FileCheck %s

declare void @sink(i32)

define i32 @test_const_movea() {
; CHECK-LABEL: test_const_movea:
; CHECK: movea 1023, r0, r10
  ret i32 1023
}

define i32 @test_const_movhi() {
; CHECK-LABEL: test_const_movhi:
; CHECK: movhi 16, r0, r10
  ret i32 1048576
}

define void @test_br16(i32 %c) {
; CHECK-LABEL: test_br16:
; CHECK: br .LBB
  %cond = icmp eq i32 %c, 0
  br i1 %cond, label %then, label %else
then:
  call void @sink(i32 3)
  br label %merge
else:
  call void @sink(i32 7)
  br label %merge
merge:
  call void @sink(i32 99)
  ret void
}

define i32 @test_compress_add16(i32 %n) {
; CHECK-LABEL: test_compress_add16:
; CHECK: add 3, r{{[0-9]+}}
entry:
  br label %loop
loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %next = add i32 %i, 3
  %done = icmp eq i32 %next, %n
  br i1 %done, label %exit, label %loop
exit:
  ret i32 %next
}
