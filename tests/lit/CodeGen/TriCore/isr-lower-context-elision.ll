; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s --check-prefixes=CHECK,TC37
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s --check-prefixes=CHECK,TC49

@mmio_flag = global i32 0, align 4
@mmio_ctrl = global i32 0, align 4
@mmio_arr = global [12 x i32] zeroinitializer, align 4

declare void @helper()

; 1. Trivial leaf ISR: upper-context registers only, no svlcx/rslcx, returns rfe.
define void @leaf_isr_trivial() "interrupt"="isr" {
; CHECK-LABEL: leaf_isr_trivial:
; CHECK-NOT: svlcx
; CHECK-NOT: rslcx
; CHECK: st.w
; CHECK: rfe
  store volatile i32 1, ptr @mmio_flag, align 4
  ret void
}

; 2. Trivial leaf Trap handler: no svlcx/rslcx, returns rfe.
define void @leaf_trap_trivial() "interrupt"="trap" {
; CHECK-LABEL: leaf_trap_trivial:
; CHECK-NOT: svlcx
; CHECK-NOT: rslcx
; CHECK: st.w
; CHECK: rfe
  store volatile i32 2, ptr @mmio_flag, align 4
  ret void
}

; 3. Trivial leaf Hypervisor handler: no svlcx/rslcx, returns rfh (TC49) / rfe (TC37).
define void @leaf_hv_trivial() "interrupt"="hv" {
; CHECK-LABEL: leaf_hv_trivial:
; CHECK-NOT: svlcx
; CHECK-NOT: rslcx
; CHECK: st.w
; TC49: rfh
; TC37: rfe
  store volatile i32 3, ptr @mmio_flag, align 4
  ret void
}

; 4. Moderate leaf ISR with arithmetic and volatile MMIO stores within upper-context capacity.
define void @leaf_isr_arith_mmio() "interrupt"="isr" {
; CHECK-LABEL: leaf_isr_arith_mmio:
; CHECK-NOT: svlcx
; CHECK-NOT: rslcx
; CHECK: ld.w d{{8|9|1[0-5]}},
; CHECK: st.w
; CHECK: rfe
  %v0 = load volatile i32, ptr @mmio_flag, align 4
  %v1 = load volatile i32, ptr @mmio_ctrl, align 4
  %s0 = add i32 %v0, %v1
  %s1 = xor i32 %s0, 255
  %s2 = add i32 %s1, 7
  store volatile i32 %s2, ptr @mmio_ctrl, align 4
  ret void
}

; 5. Non-leaf ISR calling another function: must emit svlcx and rslcx + rfe.
define void @nonleaf_isr_call() "interrupt"="isr" {
; CHECK-LABEL: nonleaf_isr_call:
; CHECK: svlcx
; CHECK: call helper
; CHECK: rslcx
; CHECK: rfe
  call void @helper()
  ret void
}

; 6. Non-leaf HV handler calling another function: svlcx + rslcx + rfh/rfe.
define void @nonleaf_hv_call() "interrupt"="hv" {
; CHECK-LABEL: nonleaf_hv_call:
; CHECK: svlcx
; CHECK: call helper
; CHECK: rslcx
; TC49: rfh
; TC37: rfe
  call void @helper()
  ret void
}

; 7. Leaf ISR with high register pressure (>8 live data values) spills into
;    lower-context registers and must emit svlcx/rslcx.
define void @leaf_isr_high_reg_pressure() "interrupt"="isr" {
; CHECK-LABEL: leaf_isr_high_reg_pressure:
; CHECK: svlcx
; CHECK: rslcx
; CHECK: rfe
  %p0 = getelementptr inbounds [12 x i32], ptr @mmio_arr, i32 0, i32 0
  %p1 = getelementptr inbounds [12 x i32], ptr @mmio_arr, i32 0, i32 1
  %p2 = getelementptr inbounds [12 x i32], ptr @mmio_arr, i32 0, i32 2
  %p3 = getelementptr inbounds [12 x i32], ptr @mmio_arr, i32 0, i32 3
  %p4 = getelementptr inbounds [12 x i32], ptr @mmio_arr, i32 0, i32 4
  %p5 = getelementptr inbounds [12 x i32], ptr @mmio_arr, i32 0, i32 5
  %p6 = getelementptr inbounds [12 x i32], ptr @mmio_arr, i32 0, i32 6
  %p7 = getelementptr inbounds [12 x i32], ptr @mmio_arr, i32 0, i32 7
  %p8 = getelementptr inbounds [12 x i32], ptr @mmio_arr, i32 0, i32 8
  %p9 = getelementptr inbounds [12 x i32], ptr @mmio_arr, i32 0, i32 9
  %v0 = load volatile i32, ptr %p0, align 4
  %v1 = load volatile i32, ptr %p1, align 4
  %v2 = load volatile i32, ptr %p2, align 4
  %v3 = load volatile i32, ptr %p3, align 4
  %v4 = load volatile i32, ptr %p4, align 4
  %v5 = load volatile i32, ptr %p5, align 4
  %v6 = load volatile i32, ptr %p6, align 4
  %v7 = load volatile i32, ptr %p7, align 4
  %v8 = load volatile i32, ptr %p8, align 4
  %v9 = load volatile i32, ptr %p9, align 4
  %a0 = add i32 %v0, %v9
  %a1 = xor i32 %v1, %v8
  %a2 = add i32 %v2, %v7
  %a3 = xor i32 %v3, %v6
  %a4 = add i32 %v4, %v5
  store volatile i32 %a0, ptr %p0, align 4
  store volatile i32 %a1, ptr %p1, align 4
  store volatile i32 %a2, ptr %p2, align 4
  store volatile i32 %a3, ptr %p3, align 4
  store volatile i32 %a4, ptr %p4, align 4
  store volatile i32 %v0, ptr %p5, align 4
  store volatile i32 %v1, ptr %p6, align 4
  store volatile i32 %v2, ptr %p7, align 4
  store volatile i32 %v3, ptr %p8, align 4
  store volatile i32 %v4, ptr %p9, align 4
  ret void
}

; 8. Leaf ISR containing inline assembly must fail closed and emit svlcx/rslcx.
define void @leaf_isr_inline_asm() "interrupt"="isr" {
; CHECK-LABEL: leaf_isr_inline_asm:
; CHECK: svlcx
; CHECK: dsync
; CHECK: rslcx
; CHECK: rfe
  call void asm sideeffect "dsync", ""()
  ret void
}

; 9. Leaf ISR with a large stack frame (>32 KiB) forcing A3 materialization in
;    eliminateFrameIndex must emit svlcx/rslcx.
define void @leaf_isr_large_frame_a3() "interrupt"="isr" {
; CHECK-LABEL: leaf_isr_large_frame_a3:
; CHECK: svlcx
; CHECK: lea a3,
; CHECK: rslcx
; CHECK: rfe
  %slot = alloca i32, align 4
  %pad = alloca [40000 x i8], align 4
  store volatile i8 1, ptr %pad, align 4
  store volatile i32 99, ptr %slot, align 4
  %v = load volatile i32, ptr %slot, align 4
  store volatile i32 %v, ptr @mmio_flag, align 4
  ret void
}

; 10. Leaf ISR with a medium stack frame (640 B, fits in isInt<16> _bol without A3)
;     still elides svlcx/rslcx.
define void @leaf_isr_medium_frame_bol() "interrupt"="isr" {
; CHECK-LABEL: leaf_isr_medium_frame_bol:
; CHECK-NOT: svlcx
; CHECK-NOT: lea a3,
; CHECK-NOT: rslcx
; CHECK: rfe
  %slot = alloca i32, align 4
  %pad = alloca [640 x i8], align 4
  store volatile i8 1, ptr %pad, align 4
  store volatile i32 77, ptr %slot, align 4
  %v = load volatile i32, ptr %slot, align 4
  store volatile i32 %v, ptr @mmio_flag, align 4
  ret void
}

; 11. Multi-exit leaf ISR: prologue and every epilogue elide svlcx/rslcx.
define void @leaf_isr_multi_exit() "interrupt"="isr" {
; CHECK-LABEL: leaf_isr_multi_exit:
; CHECK-NOT: svlcx
; CHECK-NOT: rslcx
; CHECK: rfe
; CHECK-NOT: rslcx
; CHECK: rfe
entry:
  %v = load volatile i32, ptr @mmio_flag, align 4
  %cmp = icmp eq i32 %v, 0
  br i1 %cmp, label %zero, label %nonzero

zero:
  store volatile i32 1, ptr @mmio_ctrl, align 4
  ret void

nonzero:
  store volatile i32 2, ptr @mmio_ctrl, align 4
  ret void
}

; 12. Multi-exit non-leaf ISR: prologue emits svlcx and every epilogue emits rslcx + rfe.
define void @nonleaf_isr_multi_exit() "interrupt"="isr" {
; CHECK-LABEL: nonleaf_isr_multi_exit:
; CHECK: svlcx
; CHECK: rslcx
; CHECK: rfe
; CHECK: rslcx
; CHECK: rfe
entry:
  %v = load volatile i32, ptr @mmio_flag, align 4
  %cmp = icmp eq i32 %v, 0
  br i1 %cmp, label %zero, label %nonzero

zero:
  store volatile i32 1, ptr @mmio_ctrl, align 4
  ret void

nonzero:
  call void @helper()
  ret void
}

; 13. Leaf ISR with a counted loop: TriCoreLoopOptPass must not clobber lower-context
;     address registers (a2, a4..a7) when svlcx is elided.
define void @leaf_isr_counted_loop() "interrupt"="isr" {
; CHECK-LABEL: leaf_isr_counted_loop:
; CHECK-NOT: svlcx
; CHECK-NOT: loop a{{2|4|5|6|7}},
; CHECK-NOT: rslcx
; CHECK: rfe
entry:
  br label %loop

loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %p = getelementptr inbounds [12 x i32], ptr @mmio_arr, i32 0, i32 %i
  store volatile i32 %i, ptr %p, align 4
  %next = add nuw nsw i32 %i, 1
  %done = icmp eq i32 %next, 4
  br i1 %done, label %exit, label %loop

exit:
  ret void
}

; 14. Normal non-interrupt function preserves standard EABI register allocation order.
define i32 @normal_fn_unchanged(i32 %a, i32 %b) {
; CHECK-LABEL: normal_fn_unchanged:
; CHECK: add d2, d4, d5
; CHECK: ret
  %sum = add i32 %a, %b
  ret i32 %sum
}
