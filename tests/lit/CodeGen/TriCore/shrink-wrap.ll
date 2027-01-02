; RUN: %llc -verify-cfiinstrs -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -verify-cfiinstrs -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=asm %s -o - | %FileCheck %s

declare void @use_ptr(ptr)
declare i32 @callee(i32)

; 1. Small frame early-return guard: SUB_A16_sp is sunk into the slow path.
define i32 @early_return_small_frame(i32 %flag, i32 %x) uwtable {
entry:
  %buf = alloca [16 x i32], align 4
  %cmp = icmp eq i32 %flag, 0
  br i1 %cmp, label %fast, label %slow

fast:
  ret i32 0

slow:
  store volatile i32 %x, ptr %buf, align 4
  call void @use_ptr(ptr %buf)
  %r = load volatile i32, ptr %buf, align 4
  ret i32 %r
}

; CHECK-LABEL: early_return_small_frame:
; CHECK: .cfi_startproc
; CHECK-NOT: sub.a a10
; CHECK: {{jz|jnz|jeq|jne}}
; CHECK: sub.a a10, [[SMALL_SZ:[0-9]+]]
; CHECK-NEXT: .cfi_def_cfa_offset [[SMALL_SZ]]
; CHECK: ret
; CHECK: .cfi_def_cfa_offset 0
; CHECK: ret
; CHECK: .cfi_endproc

; 2. Large frame early-return guard: LEA32/LEA32_bol is sunk into the slow path.
define i32 @early_return_large_frame(i32 %flag, i32 %x) uwtable {
entry:
  %buf = alloca [128 x i32], align 4
  %cmp = icmp eq i32 %flag, 0
  br i1 %cmp, label %fast, label %slow

fast:
  ret i32 0

slow:
  store volatile i32 %x, ptr %buf, align 4
  call void @use_ptr(ptr %buf)
  %r = load volatile i32, ptr %buf, align 4
  ret i32 %r
}

; CHECK-LABEL: early_return_large_frame:
; CHECK: .cfi_startproc
; CHECK-NOT: lea a10, [a10]-
; CHECK: {{jz|jnz|jeq|jne}}
; CHECK: lea a10, [a10]-[[LARGE_SZ:[0-9]+]]
; CHECK-NEXT: .cfi_def_cfa_offset [[LARGE_SZ]]
; CHECK: ret
; CHECK: .cfi_def_cfa_offset 0
; CHECK: ret
; CHECK: .cfi_endproc

@global_sink = external global i32

; 3. Non-return epilogue block (diamond merge) with uwtable:
;    SP must be restored explicitly before leaving the slow block, leaving
;    CFA offset at 0 on entry to merge without bogus .cfi_restore_state.
define void @shrink_wrap_non_return_epilogue(i32 %flag, i32 %x) uwtable {
entry:
  %buf = alloca [16 x i32], align 4
  %cmp = icmp eq i32 %flag, 0
  br i1 %cmp, label %merge, label %slow

slow:
  store volatile i32 %x, ptr %buf, align 4
  call void @use_ptr(ptr %buf)
  br label %merge

merge:
  store volatile i32 1, ptr @global_sink, align 4
  ret void
}

; CHECK-LABEL: shrink_wrap_non_return_epilogue:
; CHECK: .cfi_startproc
; CHECK-NOT: sub.a a10
; CHECK: {{jz|jnz|jeq|jne}}
; CHECK: sub.a a10, [[SZ:[0-9]+]]
; CHECK-NEXT: .cfi_def_cfa_offset [[SZ]]
; CHECK-NOT: .cfi_remember_state
; CHECK: lea a10, [a10][[SZ]]
; CHECK-NEXT: .cfi_def_cfa_offset 0
; CHECK-NOT: .cfi_restore_state
; CHECK: ret
; CHECK: .cfi_endproc

; 4. Excluded: ISR keeps entry prologue before branch.
define void @isr_early_return(i32 %flag, i32 %x) "interrupt"="isr" {
entry:
  %buf = alloca [16 x i32], align 4
  %cmp = icmp eq i32 %flag, 0
  br i1 %cmp, label %fast, label %slow

fast:
  ret void

slow:
  store volatile i32 %x, ptr %buf, align 4
  call void @use_ptr(ptr %buf)
  ret void
}

; CHECK-LABEL: isr_early_return:
; CHECK: svlcx
; CHECK: sub.a a10, {{[0-9]+}}
; CHECK: {{jz|jnz|jeq|jne}}
; CHECK: rslcx
; CHECK: rfe

; 5. Excluded: trap handler keeps entry prologue before branch.
define void @trap_early_return(i32 %flag, i32 %x) "interrupt"="trap" {
entry:
  %buf = alloca [16 x i32], align 4
  %cmp = icmp eq i32 %flag, 0
  br i1 %cmp, label %fast, label %slow

fast:
  ret void

slow:
  store volatile i32 %x, ptr %buf, align 4
  call void @use_ptr(ptr %buf)
  ret void
}

; CHECK-LABEL: trap_early_return:
; CHECK: svlcx
; CHECK: sub.a a10, {{[0-9]+}}
; CHECK: {{jz|jnz|jeq|jne}}
; CHECK: rslcx
; CHECK: rfe

; 6. Excluded: hypervisor handler keeps entry prologue before branch.
define void @hv_early_return(i32 %flag, i32 %x) "interrupt"="hv" {
entry:
  %buf = alloca [16 x i32], align 4
  %cmp = icmp eq i32 %flag, 0
  br i1 %cmp, label %fast, label %slow

fast:
  ret void

slow:
  store volatile i32 %x, ptr %buf, align 4
  call void @use_ptr(ptr %buf)
  ret void
}

; CHECK-LABEL: hv_early_return:
; CHECK: svlcx
; CHECK: sub.a a10, {{[0-9]+}}
; CHECK: {{jz|jnz|jeq|jne}}
; CHECK: rslcx

; 7. Excluded: stack-realigning function keeps entry prologue before branch.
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
  %r = load volatile i32, ptr %buf, align 16
  ret i32 %r
}

; CHECK-LABEL: realign_early_return:
; CHECK: mov.aa a14, a10
; CHECK: sub.a a10, {{[0-9]+}}
; CHECK: mov.d d0, a10
; CHECK: sh d0, -4
; CHECK: sh d0, 4
; CHECK: mov.a a10, d0
; CHECK: {{jz|jnz|jeq|jne}}
