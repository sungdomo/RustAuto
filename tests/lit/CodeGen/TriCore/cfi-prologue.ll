; RUN: %llc -verify-cfiinstrs -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -verify-cfiinstrs -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=asm %s -o - | %FileCheck %s

declare void @use_ptr(ptr)

; Small fixed frame (<= 255 bytes): SUB_A16_sp updates A10 and emits .cfi_def_cfa_offset.
define i32 @cfi_small_frame(i32 %x) uwtable {
entry:
  %buf = alloca [16 x i32], align 4
  store volatile i32 %x, ptr %buf, align 4
  call void @use_ptr(ptr %buf)
  %r = load volatile i32, ptr %buf, align 4
  ret i32 %r
}

; CHECK-LABEL: cfi_small_frame:
; CHECK: .cfi_startproc
; CHECK: sub.a a10, [[SMALL_SZ:[0-9]+]]
; CHECK-NEXT: .cfi_def_cfa_offset [[SMALL_SZ]]
; CHECK-NOT: .cfi_offset
; CHECK: ret
; CHECK: .cfi_endproc

; Large fixed frame (> 255 bytes): LEA32/LEA32_bol updates A10 and emits .cfi_def_cfa_offset.
define i32 @cfi_large_frame(i32 %x) uwtable {
entry:
  %buf = alloca [128 x i32], align 4
  store volatile i32 %x, ptr %buf, align 4
  call void @use_ptr(ptr %buf)
  %r = load volatile i32, ptr %buf, align 4
  ret i32 %r
}

; CHECK-LABEL: cfi_large_frame:
; CHECK: .cfi_startproc
; CHECK: lea a10, [a10]-[[LARGE_SZ:[0-9]+]]
; CHECK-NEXT: .cfi_def_cfa_offset [[LARGE_SZ]]
; CHECK-NOT: .cfi_offset
; CHECK: ret
; CHECK: .cfi_endproc

; Dynamic-alloca frame: MOV_AA16 copies A10 into A14 (DWARF reg 30) and emits
; .cfi_def_cfa_register 30 without emitting .cfi_def_cfa_offset for SP adjustments.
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
; CHECK: mov.aa a14, a10
; CHECK-NEXT: .cfi_def_cfa_register 30
; CHECK-NOT: .cfi_def_cfa_offset
; CHECK-NOT: .cfi_offset
; CHECK: ret
; CHECK: .cfi_endproc
