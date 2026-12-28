; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=asm %s -o - | %FileCheck %s

declare i32 @llvm.fshr.i32(i32, i32, i32)

define i64 @test_shl64_var(i64 %x, i64 %amt) {
; CHECK-LABEL: test_shl64_var:
; CHECK-NOT: call __ashldi3
; CHECK-NOT: call
; CHECK-DAG: sh d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK-DAG: dextr d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK-DAG: sel d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK: ret
  %r = shl i64 %x, %amt
  ret i64 %r
}

define i64 @test_lshr64_var(i64 %x, i64 %amt) {
; CHECK-LABEL: test_lshr64_var:
; CHECK-NOT: call __lshrdi3
; CHECK-NOT: call
; CHECK-DAG: sh d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK-DAG: dextr d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK-DAG: sel d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK: ret
  %r = lshr i64 %x, %amt
  ret i64 %r
}

define i64 @test_ashr64_var(i64 %x, i64 %amt) {
; CHECK-LABEL: test_ashr64_var:
; CHECK-NOT: call __ashrdi3
; CHECK-NOT: call
; CHECK-DAG: sha d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK-DAG: dextr d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK-DAG: sel d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK: ret
  %r = ashr i64 %x, %amt
  ret i64 %r
}

define i32 @test_fshr32_var(i32 %hi, i32 %lo, i32 %amt) {
; CHECK-LABEL: test_fshr32_var:
; CHECK-NOT: call
; CHECK: dextr d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK: sel d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK: ret
  %r = call i32 @llvm.fshr.i32(i32 %hi, i32 %lo, i32 %amt)
  ret i32 %r
}

define i64 @test_shl64_loop(i64 %init, i32 %n) {
; CHECK-LABEL: test_shl64_loop:
; CHECK-NOT: call __ashldi3
; CHECK-NOT: call
; CHECK: dextr
; CHECK: ret
entry:
  %cmp0 = icmp eq i32 %n, 0
  br i1 %cmp0, label %exit, label %loop
loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %acc = phi i64 [ %init, %entry ], [ %acc2, %loop ]
  %sh = zext i32 %i to i64
  %s = shl i64 %acc, %sh
  %acc2 = xor i64 %acc, %s
  %next = add nuw i32 %i, 1
  %done = icmp eq i32 %next, %n
  br i1 %done, label %exit, label %loop
exit:
  %res = phi i64 [ %init, %entry ], [ %acc2, %loop ]
  ret i64 %res
}
