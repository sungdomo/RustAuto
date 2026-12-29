; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O0 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s

declare void @fill_buf(ptr)
declare i32 @tail_callee(i32)

; Protected function (sspstrong): loads __stack_chk_guard, stores canary on
; stack, calls helper, reloads/compares canary, and branches to __stack_chk_fail.
; CHECK-LABEL: protected_buf:
; CHECK: hi:__stack_chk_guard
; CHECK: lo:__stack_chk_guard
; CHECK: st.w [a10]
; CHECK: call fill_buf
; CHECK: ld.w
; CHECK: {{jne|jeq}}
; CHECK: call __stack_chk_fail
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
; CHECK: hi:__stack_chk_guard
; CHECK: lo:__stack_chk_guard
; CHECK: st.w [a10]
; CHECK: call fill_buf
; CHECK: ld.w
; CHECK: {{jne|jeq}}
; CHECK: call __stack_chk_fail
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
; CHECK: hi:__stack_chk_guard
; CHECK: call tail_callee
; CHECK-NOT: j tail_callee
; CHECK: call __stack_chk_fail
define i32 @protected_no_tail(i32 %x) sspreq {
entry:
  %r = tail call i32 @tail_callee(i32 %x)
  ret i32 %r
}

; Unprotected function keeps zero stack-protector overhead.
; CHECK-LABEL: unprotected_buf:
; CHECK-NOT: __stack_chk_guard
; CHECK-NOT: __stack_chk_fail
; CHECK: call fill_buf
; CHECK: ret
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
