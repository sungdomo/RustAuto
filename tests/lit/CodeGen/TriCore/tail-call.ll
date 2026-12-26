; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs -filetype=obj %s -o %t.o
; RUN: %readelf -r %t.o | %FileCheck %s --check-prefix=RELOC

%struct.Pair = type { i32, i32 }

declare i32 @callee2(i32, i32)
declare ptr @callee_ptr(ptr, i32)
declare void @use_buf(ptr)
declare i32 @callee5(i32, i32, i32, i32, i32)
declare i32 @vararg_callee(i32, ...)
declare i32 @byval_callee(ptr byval(%struct.Pair) align 4)
declare void @void_callee(i32)

; Direct register-only sibling tail call: emits `j callee2` without `call` or `ret`.
; CHECK-LABEL: tail_direct:
; CHECK-NOT: call
; CHECK: j callee2
; CHECK-NOT: ret
define i32 @tail_direct(i32 %a, i32 %b) {
  %sum = add i32 %a, %b
  %r = tail call i32 @callee2(i32 %sum, i32 %b)
  ret i32 %r
}

; Direct register-only sibling tail call with pointer argument and pointer return.
; CHECK-LABEL: tail_direct_ptr:
; CHECK-NOT: call
; CHECK: j callee_ptr
; CHECK-NOT: ret
define ptr @tail_direct_ptr(ptr %p, i32 %x) {
  %r = tail call ptr @callee_ptr(ptr %p, i32 %x)
  ret ptr %r
}

; Indirect register-only sibling tail call: moves target into scratch `a3` and emits `ji a3`.
; CHECK-LABEL: tail_indirect:
; CHECK-NOT: call
; CHECK: mov.a a3, d{{[0-9]+}}
; CHECK-NEXT: ji a3
; CHECK-NOT: ret
define i32 @tail_indirect(ptr %fn, i32 %a, i32 %b, i32 %c, i32 %d) {
  %r = tail call i32 %fn(i32 %a, i32 %b, i32 %c, i32 %d)
  ret i32 %r
}

; Direct tail call with a local stack frame restores `a10` explicitly before `j`.
; CHECK-LABEL: tail_with_frame:
; CHECK: sub.a a10,
; CHECK: call use_buf
; CHECK: lea a10, [a10]
; CHECK: j callee2
; CHECK-NOT: ret
define i32 @tail_with_frame(i32 %a, i32 %b) {
  %buf = alloca [8 x i32], align 4
  call void @use_buf(ptr %buf)
  %r = tail call i32 @callee2(i32 %a, i32 %b)
  ret i32 %r
}

; Tail-recursive function executes in O(1) CSA space (zero `call` instructions).
; CHECK-LABEL: tail_recursive_sum:
; CHECK-NOT: call
; CHECK: j tail_recursive_sum
define i32 @tail_recursive_sum(i32 %n, i32 %acc) {
entry:
  %cmp = icmp eq i32 %n, 0
  br i1 %cmp, label %done, label %recurse

done:
  ret i32 %acc

recurse:
  %n1 = sub i32 %n, 1
  %acc1 = add i32 %acc, %n
  %r = tail call i32 @tail_recursive_sum(i32 %n1, i32 %acc1)
  ret i32 %r
}

; Negative: interrupt handlers must preserve `rfe` and emit standard `call`.
; CHECK-LABEL: isr_no_tail:
; CHECK: svlcx
; CHECK: call void_callee
; CHECK: rslcx
; CHECK: rfe
define void @isr_no_tail() "interrupt"="isr" {
  tail call void @void_callee(i32 7)
  ret void
}

; Negative: variadic caller must emit standard `call`.
; CHECK-LABEL: vararg_caller_no_tail:
; CHECK: call callee2
; CHECK: ret
define i32 @vararg_caller_no_tail(i32 %a, ...) {
  %r = tail call i32 @callee2(i32 %a, i32 1)
  ret i32 %r
}

; Negative: variadic callee must emit standard `call`.
; CHECK-LABEL: vararg_callee_no_tail:
; CHECK: call vararg_callee
; CHECK: ret
define i32 @vararg_callee_no_tail(i32 %a, i32 %b) {
  %r = tail call i32 (i32, ...) @vararg_callee(i32 %a, i32 %b)
  ret i32 %r
}

; Negative: `byval` argument must emit standard `call`.
; CHECK-LABEL: byval_no_tail:
; CHECK: call byval_callee
; CHECK: ret
define i32 @byval_no_tail(ptr %p) {
  %r = tail call i32 @byval_callee(ptr byval(%struct.Pair) align 4 %p)
  ret i32 %r
}

; Negative: `sret` mismatch (sret caller calling non-sret callee) must emit standard `call`.
; CHECK-LABEL: sret_mismatch_no_tail:
; CHECK: call void_callee
; CHECK: ret
define void @sret_mismatch_no_tail(ptr sret(%struct.Pair) align 4 %out, i32 %x) {
  tail call void @void_callee(i32 %x)
  ret void
}

; Negative: outgoing stack arguments (>4 scalar i32 args) must emit standard `call`.
; CHECK-LABEL: stack_args_no_tail:
; CHECK: call callee5
; CHECK: ret
define i32 @stack_args_no_tail(i32 %a, i32 %b, i32 %c, i32 %d, i32 %e) {
  %r = tail call i32 @callee5(i32 %a, i32 %b, i32 %c, i32 %d, i32 %e)
  ret i32 %r
}

; RELOC: callee2
; RELOC: callee_ptr
