; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O0 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g3m -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s

declare void @fill_buf(ptr)
declare i32 @tail_callee(i32)

; Protected function (sspstrong): loads __stack_chk_guard, stores canary on
; stack, calls helper, reloads/compares canary, and branches to __stack_chk_fail.
; CHECK-LABEL: protected_buf:
; CHECK: mov __stack_chk_guard, r{{[0-9]+}}
; CHECK: ld.w 0[r{{[0-9]+}}], r{{[0-9]+}}
; CHECK: {{s?}}st.w r{{[0-9]+}},
; CHECK: jarl fill_buf, r31
; CHECK: {{s?}}ld.w
; CHECK: cmp r{{[0-9]+}}, r{{[0-9]+}}
; CHECK: {{bne|beq}}
; CHECK: jarl __stack_chk_fail, r31
define i32 @protected_buf(i32 %x) sspstrong {
entry:
  %buf = alloca [16 x i8], align 4
  call void @fill_buf(ptr %buf)
  %p = getelementptr inbounds [16 x i8], ptr %buf, i32 0, i32 0
  %v = load i8, ptr %p, align 1
  %z = zext i8 %v to i32
  %r = add i32 %z, %x
  ret i32 %r
}

; Protected function under -Oz (minsize optsize): emits full canary check.
; CHECK-LABEL: protected_buf_oz:
; CHECK: mov __stack_chk_guard, r{{[0-9]+}}
; CHECK: ld.w 0[r{{[0-9]+}}], r{{[0-9]+}}
; CHECK: {{s?}}st.w r{{[0-9]+}},
; CHECK: jarl fill_buf, r31
; CHECK: {{s?}}ld.w
; CHECK: cmp r{{[0-9]+}}, r{{[0-9]+}}
; CHECK: {{bne|beq}}
; CHECK: jarl __stack_chk_fail, r31
define i32 @protected_buf_oz(i32 %x) sspstrong minsize optsize {
entry:
  %buf = alloca [16 x i8], align 4
  call void @fill_buf(ptr %buf)
  %p = getelementptr inbounds [16 x i8], ptr %buf, i32 0, i32 0
  %v = load i8, ptr %p, align 1
  %z = zext i8 %v to i32
  %r = add i32 %z, %x
  ret i32 %r
}

; Protected function with sspreq must not bypass epilogue check via tail call.
; CHECK-LABEL: protected_no_tail:
; CHECK: mov __stack_chk_guard, r{{[0-9]+}}
; CHECK: jarl tail_callee, r31
; CHECK-NOT: jr tail_callee
; CHECK: jarl __stack_chk_fail, r31
define i32 @protected_no_tail(i32 %x) sspreq {
entry:
  %r = tail call i32 @tail_callee(i32 %x)
  ret i32 %r
}

; Unprotected function keeps zero stack-protector overhead.
; CHECK-LABEL: unprotected_buf:
; CHECK-NOT: __stack_chk_guard
; CHECK-NOT: __stack_chk_fail
; CHECK: jarl fill_buf, r31
define i32 @unprotected_buf(i32 %x) {
entry:
  %buf = alloca [16 x i8], align 4
  call void @fill_buf(ptr %buf)
  %p = getelementptr inbounds [16 x i8], ptr %buf, i32 0, i32 0
  %v = load i8, ptr %p, align 1
  %z = zext i8 %v to i32
  %r = add i32 %z, %x
  ret i32 %r
}
