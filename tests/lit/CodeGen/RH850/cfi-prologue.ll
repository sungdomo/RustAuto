; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -filetype=asm %s -o - | %FileCheck %s

declare void @callee(i32)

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
