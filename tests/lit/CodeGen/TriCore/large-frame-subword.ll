; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=asm %s -o - | %FileCheck %s

; Regression test for CI failure (run 51539038973): subword frame accesses at
; offset >= 512 must lower directly to 32-bit BOL instructions and never
; oscillate with repeated `lea a3, [a3]32764` steps.

declare void @use_ptr(ptr)

define zeroext i8 @load_byte_high(i8 %v) {
; CHECK-LABEL: load_byte_high:
; CHECK-NOT: lea a3, [a3]32764
; CHECK: ret
entry:
  %buf = alloca [640 x i8], align 4
  %s = alloca i8, align 1
  call void @use_ptr(ptr %buf)
  store volatile i8 %v, ptr %s, align 1
  %r = load volatile i8, ptr %s, align 1
  ret i8 %r
}

define signext i16 @load_half_high(i16 %v) {
; CHECK-LABEL: load_half_high:
; CHECK-NOT: lea a3, [a3]32764
; CHECK: ret
entry:
  %buf = alloca [640 x i8], align 4
  %s = alloca i16, align 2
  call void @use_ptr(ptr %buf)
  store volatile i16 %v, ptr %s, align 2
  %r = load volatile i16, ptr %s, align 2
  ret i16 %r
}

define i32 @load_word_high(i32 %v) {
; CHECK-LABEL: load_word_high:
; CHECK-NOT: lea a3, [a3]32764
; CHECK: ret
entry:
  %buf = alloca [640 x i8], align 4
  %s = alloca i32, align 4
  call void @use_ptr(ptr %buf)
  store volatile i32 %v, ptr %s, align 4
  %r = load volatile i32, ptr %s, align 4
  ret i32 %r
}
