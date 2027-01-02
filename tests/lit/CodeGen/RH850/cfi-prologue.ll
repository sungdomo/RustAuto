; RUN: %llc -verify-cfiinstrs -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -verify-cfiinstrs -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -mattr=+ccrh -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefix=CCRH

declare void @callee(i32)
declare i32 @callee_ret(i32)
declare void @use_ptr(ptr)
declare void @llvm.va_start.p0(ptr)
declare void @llvm.va_end.p0(ptr)

define i32 @cfi_test(i32 %x) uwtable {
  %a = add i32 %x, 1
  call void @callee(i32 %a)
  %b = add i32 %a, %x
  ret i32 %b
}

; CHECK-LABEL: cfi_test:
; CHECK: .cfi_startproc
; CHECK: prepare {r20, r21, lp}, 0
; CHECK: .cfi_def_cfa_offset 12
; CHECK-DAG: .cfi_offset 20, -4
; CHECK-DAG: .cfi_offset 21, -8
; CHECK-DAG: .cfi_offset 31, -12
; CHECK: dispose 0, {r20, r21, lp}, [lp]
; CHECK: .cfi_endproc

; Multi-exit function with a mid-function return and large local stack (> 124 B):
; CFIInstrInserter restores the active CFA offset and saved lp at the second exit block.
define i32 @cfi_multi_exit(i32 %cond, i32 %x) uwtable {
entry:
  %buf = alloca [64 x i32], align 4
  store volatile i32 %x, ptr %buf, align 4
  %cmp = icmp eq i32 %cond, 0
  br i1 %cmp, label %early, label %slow

early:
  %v0 = load volatile i32, ptr %buf, align 4
  ret i32 %v0

slow:
  call void @use_ptr(ptr %buf)
  %v1 = load volatile i32, ptr %buf, align 4
  %r = tail call i32 @callee_ret(i32 %v1)
  ret i32 %r
}

; CHECK-LABEL: cfi_multi_exit:
; CHECK: .cfi_startproc
; CHECK: prepare {{{.*}}lp}, 0
; CHECK: .cfi_def_cfa_offset 4
; CHECK: .cfi_offset 31, -4
; CHECK: addi -256, r3, r3
; CHECK-NEXT: .cfi_def_cfa_offset 260
; CHECK-NOT: .cfi_remember_state
; CHECK: addi 256, r3, r3
; CHECK-NEXT: .cfi_def_cfa_offset 4
; CHECK: dispose 0, {lp}
; CHECK-NEXT: .cfi_def_cfa_offset 0
; CHECK-NEXT: .cfi_restore 31
; CHECK-NOT: .cfi_restore_state
; CHECK: .cfi_def_cfa_offset 260
; CHECK-NEXT: .cfi_offset 31, -4
; CHECK: addi 256, r3, r3
; CHECK-NEXT: .cfi_def_cfa_offset 4
; CHECK: dispose 0, {lp}, [lp]
; CHECK: .cfi_endproc

; Dynamic-alloca frame using r29 as frame pointer:
; prologue switches CFA to r29 (29), epilogue restores CFA to r3 (3).
define i32 @cfi_dynamic_alloca(i32 %n) uwtable {
entry:
  %buf = alloca i32, i32 %n, align 4
  store volatile i32 %n, ptr %buf, align 4
  call void @use_ptr(ptr %buf)
  %r = load volatile i32, ptr %buf, align 4
  ret i32 %r
}

; CHECK-LABEL: cfi_dynamic_alloca:
; CHECK: .cfi_startproc
; CHECK: prepare {{{.*}}r29{{.*}}lp}
; CHECK: .cfi_def_cfa_offset
; CHECK-DAG: .cfi_offset 29, -{{[0-9]+}}
; CHECK-DAG: .cfi_offset 31, -{{[0-9]+}}
; CHECK: mov r3, r29
; CHECK-NEXT: .cfi_def_cfa_register 29
; CHECK: mov r29, r3
; CHECK-NEXT: .cfi_def_cfa_register 3
; CHECK: dispose {{[0-9]+}}, {{{.*}}r29{{.*}}lp}, [lp]
; CHECK: .cfi_endproc

; Variadic function under CC-RH ABI with VarArgsSaveSize (12 bytes for r7..r9):
; non-folded dispose emits post-dispose CFA offset, .cfi_restore, and final offset 0.
define i32 @cfi_varargs(i32 %a, ...) uwtable "target-features"="+ccrh" {
entry:
  %ap = alloca ptr, align 4
  call void @llvm.va_start.p0(ptr %ap)
  %p = load ptr, ptr %ap, align 4
  %v = load i32, ptr %p, align 4
  call void @llvm.va_end.p0(ptr %ap)
  call void @callee(i32 %v)
  %sum = add i32 %v, %a
  ret i32 %sum
}

; CCRH-LABEL: cfi_varargs:
; CCRH: .cfi_startproc
; CCRH: add -12, r3
; CCRH-NEXT: .cfi_def_cfa_offset 12
; CCRH: prepare {{{.*}}lp}
; CCRH: .cfi_offset 31, -{{[0-9]+}}
; CCRH: dispose {{[0-9]+}}, {{{.*}}lp}
; CCRH-NEXT: .cfi_def_cfa_offset 12
; CCRH: .cfi_restore 31
; CCRH: add 12, r3
; CCRH-NEXT: .cfi_def_cfa_offset 0
; CCRH: jmp [r31]
; CCRH: .cfi_endproc

; Non-banked interrupt handler (non-prepare path):
; emits .cfi_offset for spilled caller-saved GPRs and lp, and epilogue .cfi_restore + offset 0.
define void @cfi_isr_ei(i32 %x) uwtable "interrupt"="ei" {
entry:
  call void @callee(i32 %x)
  ret void
}

; CHECK-LABEL: cfi_isr_ei:
; CHECK: .cfi_startproc
; CHECK: addi -[[ISR_SZ:[0-9]+]], r3, r3
; CHECK-NEXT: .cfi_def_cfa_offset [[ISR_SZ]]
; CHECK-DAG: .cfi_offset 6, -{{[0-9]+}}
; CHECK-DAG: .cfi_offset 31, -{{[0-9]+}}
; CHECK: jarl callee
; CHECK-DAG: .cfi_restore 6
; CHECK-DAG: .cfi_restore 31
; CHECK: addi [[ISR_SZ]], r3, r3
; CHECK-NEXT: .cfi_def_cfa_offset 0
; CHECK: eiret
; CHECK: .cfi_endproc

; Function without uwtable (nounwind) must emit zero CFI directives.
define i32 @cfi_nounwind(i32 %x) nounwind {
  %a = add i32 %x, 1
  call void @callee(i32 %a)
  %b = add i32 %a, %x
  ret i32 %b
}

; CHECK-LABEL: cfi_nounwind:
; CHECK-NOT: .cfi_def_cfa_offset
; CHECK-NOT: .cfi_offset
; CHECK-NOT: .cfi_restore
; CHECK: dispose 0, {r20, r21, lp}, [lp]
