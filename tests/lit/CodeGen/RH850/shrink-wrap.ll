; RUN: %llc -verify-cfiinstrs -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -verify-cfiinstrs -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -mattr=+ccrh -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefix=CCRH

declare i32 @callee(i32)
declare void @use_ptr(ptr)
declare void @llvm.va_start.p0(ptr)
declare void @llvm.va_end.p0(ptr)

; 1. Normal early-return guard: fast path returns via jmp [lp] before PREPARE32.
define i32 @early_return_guard(i32 %flag, i32 %x) uwtable {
entry:
  %cmp = icmp eq i32 %flag, 0
  br i1 %cmp, label %fast, label %slow

fast:
  ret i32 0

slow:
  %a = call i32 @callee(i32 %x)
  %b = add i32 %a, %x
  ret i32 %b
}

; CHECK-LABEL: early_return_guard:
; CHECK: .cfi_startproc
; CHECK-NOT: prepare
; CHECK: cmp 0, r6
; CHECK: {{be|bne}}
; CHECK: prepare {{{.*}}lp}, 0
; CHECK: .cfi_def_cfa_offset 8
; CHECK: dispose 0, {{{.*}}lp}, [lp]
; CHECK: .cfi_def_cfa_offset 0
; CHECK: .cfi_restore 20
; CHECK: .cfi_restore 31
; CHECK: jmp [r31]
; CHECK: .cfi_endproc

; 2. PSW liveness guard: slow path uses a large frame (> 124 B, requiring ADDI32_ri
;    which defines PSW) and ends with a conditional branch reading PSW.
;    canUseAsEpilogue must reject placing ADDI32_ri between cmp and the branch,
;    pushing the epilogue to slow_exit while keeping prepare sunk into slow.
define i32 @psw_live_epilogue(i32 %flag, i32 %x) {
entry:
  %buf = alloca [64 x i32], align 4
  %cmp0 = icmp eq i32 %flag, 0
  br i1 %cmp0, label %fast, label %slow

fast:
  ret i32 0

slow:
  store volatile i32 %x, ptr %buf, align 4
  call void @use_ptr(ptr %buf)
  %v = load volatile i32, ptr %buf, align 4
  %cmp1 = icmp eq i32 %v, 42
  br i1 %cmp1, label %b1, label %b2

b1:
  br label %slow_exit

b2:
  br label %slow_exit

slow_exit:
  %res = phi i32 [ 1, %b1 ], [ 2, %b2 ]
  ret i32 %res
}

; CHECK-LABEL: psw_live_epilogue:
; CHECK-NOT: prepare
; CHECK: cmp 0, r6
; CHECK: prepare
; CHECK: cmp
; CHECK-NOT: addi {{[0-9]+}}, r3, r3
; CHECK-NEXT: {{be|bne|blt|bge|bgt|ble}}
; CHECK: addi 256, r3, r3
; CHECK-NEXT: .cfi_def_cfa_offset 4
; CHECK: dispose 0, {lp}, [lp]
; CHECK: .cfi_def_cfa_offset 0
; CHECK: .cfi_restore 31
; CHECK: jmp [r31]

; 3. Excluded: interrupt handler keeps entry prologue and EIRET exit.
define void @isr_early_return(i32 %flag, i32 %x) "interrupt"="ei" {
entry:
  %cmp = icmp eq i32 %flag, 0
  br i1 %cmp, label %fast, label %slow

fast:
  ret void

slow:
  %r = call i32 @callee(i32 %x)
  ret void
}

; CHECK-LABEL: isr_early_return:
; CHECK: addi -{{[0-9]+}}, r3, r3
; CHECK: cmp 0, r6
; CHECK: eiret

; 4. Excluded: CC-RH varargs function keeps entry prologue before branch.
define i32 @varargs_early_return(i32 %flag, ...) "target-features"="+ccrh" {
entry:
  %ap = alloca ptr, align 4
  %cmp = icmp eq i32 %flag, 0
  br i1 %cmp, label %fast, label %slow

fast:
  ret i32 0

slow:
  call void @llvm.va_start.p0(ptr %ap)
  %p = load ptr, ptr %ap, align 4
  %v = load i32, ptr %p, align 4
  call void @llvm.va_end.p0(ptr %ap)
  %r = call i32 @callee(i32 %v)
  ret i32 %r
}

; CCRH-LABEL: varargs_early_return:
; CCRH: add -12, r3
; CCRH: prepare {{{.*}}lp}
; CCRH: cmp 0, r6

; 5. Excluded: stack-realigning function keeps entry prologue before branch.
define i32 @realign_early_return(i32 %flag, i32 %x) {
entry:
  %buf = alloca [4 x i32], align 16
  %cmp = icmp eq i32 %flag, 0
  br i1 %cmp, label %fast, label %slow

fast:
  ret i32 0

slow:
  store volatile i32 %x, ptr %buf, align 16
  call void @use_ptr(ptr %buf)
  %v = load volatile i32, ptr %buf, align 16
  ret i32 %v
}

; CHECK-LABEL: realign_early_return:
; CHECK: prepare {{{.*}}r29{{.*}}}
; CHECK: mov r3, r29
; CHECK: shr 4, r3
; CHECK: shl 4, r3
; CHECK: cmp 0, r6

@global_sink = external global i32

; 6. Non-return epilogue block (diamond merge):
;    DISPOSE32 (not folded DISPOSE32_RET) must restore CSRs before falling into merge.
define void @shrink_wrap_non_return_epilogue(i32 %flag, i32 %x) uwtable {
entry:
  %cmp = icmp eq i32 %flag, 0
  br i1 %cmp, label %merge, label %slow

slow:
  %r = call i32 @callee(i32 %x)
  store volatile i32 %r, ptr @global_sink, align 4
  br label %merge

merge:
  store volatile i32 1, ptr @global_sink, align 4
  ret void
}

; CHECK-LABEL: shrink_wrap_non_return_epilogue:
; CHECK: .cfi_startproc
; CHECK-NOT: prepare
; CHECK: cmp 0, r6
; CHECK: prepare {lp}, 0
; CHECK: .cfi_def_cfa_offset 4
; CHECK: .cfi_offset 31, -4
; CHECK: jarl callee, r31
; CHECK-NOT: .cfi_remember_state
; CHECK: dispose 0, {lp}
; CHECK-NOT: [lp]
; CHECK-NEXT: .cfi_def_cfa_offset 0
; CHECK-NEXT: .cfi_restore 31
; CHECK-NOT: .cfi_restore_state
; CHECK: jmp [r31]
; CHECK: .cfi_endproc
