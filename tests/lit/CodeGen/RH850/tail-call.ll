; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -verify-machineinstrs -filetype=obj %s -o %t.o
; RUN: %readelf -r %t.o | %FileCheck %s --check-prefix=RELOC

%struct.Pair = type { i32, i32 }

declare i32 @callee2(i32, i32)
declare i32 @helper1(i32)
declare i32 @callee5(i32, i32, i32, i32, i32)
declare i32 @vararg_callee(i32, ...)
declare i32 @byval_callee(ptr byval(%struct.Pair) align 4)
declare void @void_callee(i32)

; Direct register-only sibling tail call: emits `jr callee2` without `prepare`, `dispose`, or `jarl`.
; CHECK-LABEL: tail_direct:
; CHECK-NOT: prepare
; CHECK-NOT: dispose
; CHECK-NOT: jarl
; CHECK: jr callee2
; CHECK-NOT: jmp [r31]
define i32 @tail_direct(i32 %a, i32 %b) {
  %sum = add i32 %a, %b
  %r = tail call i32 @callee2(i32 %sum, i32 %b)
  ret i32 %r
}

; Indirect register-only sibling tail call: uses caller-saved non-argument register r10..r19.
; CHECK-LABEL: tail_indirect:
; CHECK-NOT: prepare
; CHECK-NOT: dispose
; CHECK-NOT: jarl
; CHECK: jmp [r1{{[0-9]}}]
define i32 @tail_indirect(ptr %fn, i32 %a, i32 %b, i32 %c, i32 %d) {
  %r = tail call i32 %fn(i32 %a, i32 %b, i32 %c, i32 %d)
  ret i32 %r
}

; Tail call after a non-tail call restores callee-saved registers with non-returning `dispose` before `jr`.
; CHECK-LABEL: tail_with_csr:
; CHECK: prepare
; CHECK: jarl helper1, r31
; CHECK: dispose {{[0-9]+}}, {
; CHECK-NOT: [r31]
; CHECK: jr callee2
define i32 @tail_with_csr(i32 %a, i32 %b) {
  %h = call i32 @helper1(i32 %a)
  %sum = add i32 %h, %b
  %r = tail call i32 @callee2(i32 %sum, i32 %b)
  ret i32 %r
}

; Tail call with local stack frame (no CSRs) restores `r3` before `jr`.
; CHECK-LABEL: tail_with_frame:
; CHECK-NOT: prepare
; CHECK-NOT: dispose
; CHECK: add{{i?}} -{{[0-9]+}}, r3
; CHECK: add{{i?}} {{[0-9]+}}, r3
; CHECK: jr callee2
define i32 @tail_with_frame(i32 %a, i32 %b) {
  %slot = alloca i32, align 4
  store volatile i32 %a, ptr %slot, align 4
  %v = load volatile i32, ptr %slot, align 4
  %r = tail call i32 @callee2(i32 %v, i32 %b)
  ret i32 %r
}

; Tail-recursive function executes with zero `r31` stack spills and zero `jarl`.
; CHECK-LABEL: tail_recursive_sum:
; CHECK-NOT: prepare
; CHECK-NOT: dispose
; CHECK-NOT: jarl
; CHECK: jr tail_recursive_sum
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

; Negative: interrupt handlers must preserve `eiret` and emit standard `jarl`.
; CHECK-LABEL: isr_no_tail:
; CHECK: jarl void_callee, r31
; CHECK: eiret
define void @isr_no_tail() "interrupt"="ei" {
  tail call void @void_callee(i32 7)
  ret void
}

; Negative: variadic caller must emit standard `jarl`.
; CHECK-LABEL: vararg_caller_no_tail:
; CHECK: jarl callee2, r31
define i32 @vararg_caller_no_tail(i32 %a, ...) {
  %r = tail call i32 @callee2(i32 %a, i32 1)
  ret i32 %r
}

; Negative: variadic callee must emit standard `jarl`.
; CHECK-LABEL: vararg_callee_no_tail:
; CHECK: jarl vararg_callee, r31
define i32 @vararg_callee_no_tail(i32 %a, i32 %b) {
  %r = tail call i32 (i32, ...) @vararg_callee(i32 %a, i32 %b)
  ret i32 %r
}

; Negative: `byval` argument must emit standard `jarl`.
; CHECK-LABEL: byval_no_tail:
; CHECK: jarl byval_callee, r31
define i32 @byval_no_tail(ptr %p) {
  %r = tail call i32 @byval_callee(ptr byval(%struct.Pair) align 4 %p)
  ret i32 %r
}

; Negative: `sret` mismatch (sret caller calling non-sret callee) must emit standard `jarl`.
; CHECK-LABEL: sret_mismatch_no_tail:
; CHECK: jarl void_callee, r31
define void @sret_mismatch_no_tail(ptr sret(%struct.Pair) align 4 %out, i32 %x) {
  tail call void @void_callee(i32 %x)
  ret void
}

; Negative: outgoing stack arguments (>4 scalar i32 args) must emit standard `jarl`.
; CHECK-LABEL: stack_args_no_tail:
; CHECK: jarl callee5, r31
define i32 @stack_args_no_tail(i32 %a, i32 %b, i32 %c, i32 %d, i32 %e) {
  %r = tail call i32 @callee5(i32 %a, i32 %b, i32 %c, i32 %d, i32 %e)
  ret i32 %r
}

; RELOC: callee2
