; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g3m -O2 -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -filetype=asm %s -o - | %FileCheck %s

define i64 @test_shl64_var(i64 %x, i64 %amt) {
; CHECK-LABEL: test_shl64_var:
; CHECK-NOT: jarl __ashldi3
; CHECK-NOT: jarl
; CHECK-DAG: shl r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; CHECK-DAG: shr r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; CHECK-DAG: cmov
; CHECK: jmp [r31]
  %r = shl i64 %x, %amt
  ret i64 %r
}

define i64 @test_lshr64_var(i64 %x, i64 %amt) {
; CHECK-LABEL: test_lshr64_var:
; CHECK-NOT: jarl __lshrdi3
; CHECK-NOT: jarl
; CHECK-DAG: shr r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; CHECK-DAG: shl r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; CHECK-DAG: cmov
; CHECK: jmp [r31]
  %r = lshr i64 %x, %amt
  ret i64 %r
}

define i64 @test_ashr64_var(i64 %x, i64 %amt) {
; CHECK-LABEL: test_ashr64_var:
; CHECK-NOT: jarl __ashrdi3
; CHECK-NOT: jarl
; CHECK-DAG: sar r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; CHECK-DAG: shr r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; CHECK-DAG: shl r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; CHECK-DAG: cmov
; CHECK: jmp [r31]
  %r = ashr i64 %x, %amt
  ret i64 %r
}

define i64 @test_lshr64_loop(i64 %init, i32 %n) {
; CHECK-LABEL: test_lshr64_loop:
; CHECK-NOT: jarl __lshrdi3
; CHECK-NOT: jarl
; CHECK: cmov
; CHECK: jmp [r31]
entry:
  %cmp0 = icmp eq i32 %n, 0
  br i1 %cmp0, label %exit, label %loop
loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %acc = phi i64 [ %init, %entry ], [ %acc2, %loop ]
  %sh = zext i32 %i to i64
  %s = lshr i64 %acc, %sh
  %acc2 = xor i64 %acc, %s
  %next = add nuw i32 %i, 1
  %done = icmp eq i32 %next, %n
  br i1 %done, label %exit, label %loop
exit:
  %res = phi i64 [ %init, %entry ], [ %acc2, %loop ]
  ret i64 %res
}
