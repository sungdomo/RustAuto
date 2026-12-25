; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=asm %s -o - | %FileCheck %s

define i32 @sdivrem_add(i32 %a, i32 %b) {
; CHECK-LABEL: sdivrem_add:
; CHECK: div e{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK-NOT: div {{e[0-9]+}}
; CHECK: ret
  %q = sdiv i32 %a, %b
  %r = srem i32 %a, %b
  %sum = add i32 %q, %r
  ret i32 %sum
}

define i32 @udivrem_add(i32 %a, i32 %b) {
; CHECK-LABEL: udivrem_add:
; CHECK: div.u e{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK-NOT: div.u {{e[0-9]+}}
; CHECK: ret
  %q = udiv i32 %a, %b
  %r = urem i32 %a, %b
  %sum = add i32 %q, %r
  ret i32 %sum
}

define void @sdivrem_store(i32 %a, i32 %b, ptr %qout, ptr %rout) {
; CHECK-LABEL: sdivrem_store:
; CHECK: div e{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK-NOT: div {{e[0-9]+}}
; CHECK: ret
  %q = sdiv i32 %a, %b
  %r = srem i32 %a, %b
  store i32 %q, ptr %qout, align 4
  store i32 %r, ptr %rout, align 4
  ret void
}

define void @udivrem_store(i32 %a, i32 %b, ptr %qout, ptr %rout) {
; CHECK-LABEL: udivrem_store:
; CHECK: div.u e{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK-NOT: div.u {{e[0-9]+}}
; CHECK: ret
  %q = udiv i32 %a, %b
  %r = urem i32 %a, %b
  store i32 %q, ptr %qout, align 4
  store i32 %r, ptr %rout, align 4
  ret void
}
